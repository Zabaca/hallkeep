import { words } from "./time.words.ts";

const order = new Intl.Collator(words.locale, { sensitivity: "base", numeric: true });

/** In the order that people look names up in. */
export const byName = <T>(all: readonly T[], name: (one: T) => string): T[] =>
  all.toSorted((a, b) => order.compare(name(a), name(b)));
