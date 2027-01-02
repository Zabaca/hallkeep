/*
 * The secrets that were just made, until whoever made them has copied them: an app's client secret
 * and the key of its proxy. The secrets themselves are in memory alone, gone with the page. That one
 * was made and not saved yet, or was saved, is remembered in this browser, so that nothing is called
 * saved that nobody saved.
 */

import { useSyncExternalStore } from "react";
import { whenLeft } from "../lib/holding.ts";

/**
 * Apps that were added, or given their connection, on this very visit: the ones to say "now connect
 * it" of. Later the same app is one that nobody has signed in to.
 */
export const fresh = new Set<string>();

export type Made = "secret" | "key";
/**
 * `waiting`: it was made and nobody has said that they saved it. `unsure`: a new one was asked for
 * and no answer came.
 */
export type Known = "waiting" | "saved" | "unsure";

export type Warning = { detail: string; fix: string } | undefined;

/** People came from another login server, and the app would not know all of them again. */
export const lacksIds = (notes: { code: string; detail: string; fix: string }[]): Warning =>
  notes.find((note) => note.code === "ids_missing");

const secrets = new Map<string, string>();
/** What there is to know before it is used, for as long as this page is open. */
const warnings = new Map<string, Warning>();
const listeners = new Set<() => void>();

const nameOf = (app: string, what: Made) => `hallkeep:${what}:${app}`;

const mark = (name: string, known: Known) => {
  localStorage.setItem(name, known);
  for (const listener of listeners) listener();
};

export const keep = (
  app: string,
  what: Made,
  value: string | null | undefined,
  warning?: Warning,
): void => {
  if (value === null || value === undefined) return;
  if (warning === undefined) warnings.delete(nameOf(app, what));
  else warnings.set(nameOf(app, what), warning);
  secrets.set(nameOf(app, what), value);
  mark(nameOf(app, what), "waiting");
};

/** One was made and its answer is not here: nobody can see it any more. */
export const unseen = (app: string, what: Made): void => mark(nameOf(app, what), "waiting");

/** One may have been made in the place of another. One that was lost stays lost either way. */
export const unsure = (app: string, what: Made): void => {
  const name = nameOf(app, what);
  if (localStorage.getItem(name) !== "waiting") mark(name, "unsure");
};

// Gone on without: the page said that nobody can see it again, and the mark stays "waiting".
whenLeft(() => {
  secrets.clear();
  for (const listener of listeners) listener();
});

export const saved = (app: string, what: Made): void => {
  secrets.delete(nameOf(app, what));
  mark(nameOf(app, what), "saved");
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** The secret, while it is here, and what is known of it. */
export const useMade = (app: string, what: Made) => {
  const name = nameOf(app, what);
  const value = useSyncExternalStore(subscribe, () => secrets.get(name));
  const known = useSyncExternalStore(subscribe, () => localStorage.getItem(name) as Known | null);
  return { value, known: known ?? undefined, warning: warnings.get(name) };
};
