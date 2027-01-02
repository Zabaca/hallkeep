import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import type { State } from "./keys.ts";

/** What the page says of what does not open, in each state that there is. */
export const shutSays = ({ shut, left, next, active, stop, rest, leftIsOver, isStuck }: State) => {
  const [first] = shut;
  if (first === undefined) return [];
  if (left === undefined) return [words.shut.none(shut.length), words.shut.first(1)];
  const titles = stop.map((app) => app.title);
  const what = words.shut.one(next?.id === first.id, active?.id === first.id, titles, rest.length);
  const day = theDate(left.certificate?.ends_at ?? "");
  const stay = rest.map((app) => app.title);
  if (isStuck) return [what, words.shut.overStays(day, stay)];
  return [what, words.shut.first(stop.length), ...(leftIsOver ? [words.shut.over(day)] : [])];
};
