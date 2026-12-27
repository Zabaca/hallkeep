/*
 * What words that are no name may still name: a person or an app. The line does not understand a
 * question. Where one of its words is somebody who is here or an app, it offers the log with them.
 */

import type { Api } from "../api/client.ts";
import { MOST_FOUND } from "../app/area.ts";
import { matches } from "./match.ts";

/** Words of a question, which nobody is looked for by. */
const ASKING = new Set([
  ...["who", "what", "when", "why", "how", "did", "does", "was", "were", "has", "have", "had"],
  ...["can", "could", "let", "the", "and", "for", "with", "from", "into", "about", "get", "got"],
  ...["all", "show", "give", "gave", "given", "add", "added", "open", "opened", "not", "her"],
  ...["his", "she", "they", "them", "their", "you", "this", "that", "access", "app", "group"],
]);

/** As many of the words as are looked for, so that a long sentence is not a flood of questions. */
const MOST_WORDS = 4;
/** As many apps as are looked through for one that a word names. */
const APPS = 200;

export const namingWords = (typed: string): string[] =>
  typed
    .split(/[^\p{L}\p{N}]+/u)
    .filter((one) => one.length >= 3 && !ASKING.has(one.toLowerCase()))
    .slice(0, MOST_WORDS);

export interface Named {
  people: { id: string; name: string }[];
  app: { id: string; title: string } | undefined;
}

/** The people and the app that the words of `typed` name. */
export const named = async (api: Api, typed: string, signal: AbortSignal): Promise<Named> => {
  const all = namingWords(typed);
  if (all.length === 0) return { people: [], app: undefined };
  const apps = await api.get("/apps", {}, { limit: APPS }, { signal });
  const app = apps.value.items.find((one) => all.some((word) => matches(word, one.title)));
  const rest = app === undefined ? all : all.filter((word) => !matches(word, app.title));
  const asked = await Promise.all(
    rest.map((word) => api.get("/people", {}, { search: word, limit: MOST_FOUND }, { signal })),
  );
  // By their name alone: a word of a question may well stand in somebody's address.
  const people = asked.flatMap(({ value }, at) =>
    value.items.filter((one) => matches(rest[at] ?? "", one.name)),
  );
  const once = [...new Map(people.map((one) => [one.id, one])).values()];
  return { people: once.slice(0, MOST_FOUND), app };
};
