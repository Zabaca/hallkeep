/*
 * What someone has changed in a form and not saved. It holds, for each field they touched, what was
 * there when they began and what they made of it. All else follows from that and from what is saved
 * now: what to show, what to send, and what somebody else has changed meanwhile.
 */

export type Value = string | boolean | readonly string[];

/** By the names that the API gives its fields: `title`, `oidc.groups_in_id_token`. */
export type Fields = Record<string, Value>;

export type Draft = Record<string, { was: Value; now: Value }>;

const same = (a: Value | undefined, b: Value | undefined) =>
  JSON.stringify(a) === JSON.stringify(b);

export const change = (draft: Draft, saved: Fields, name: string, now: Value): Draft => {
  const was = draft[name]?.was ?? saved[name] ?? now;
  return { ...draft, [name]: { was, now } };
};

/** What the form shows: what is saved, with what they made of it over that. */
export const shownOver = <T extends Fields>(saved: T, draft: Draft): T => {
  const made = Object.entries(draft).filter(([name]) => name in saved);
  return { ...saved, ...Object.fromEntries(made.map(([name, { now }]) => [name, now])) };
};

/** Only what is to become something else than it is. */
export const changesTo = <T extends Fields>(saved: T, draft: Draft): Partial<T> => {
  const shown = shownOver(saved, draft);
  const other = Object.entries(shown).filter(([name, now]) => !same(saved[name], now));
  return Object.fromEntries(other) as Partial<T>;
};

/** What they changed that is no longer what it was when they began. */
export const conflictsWith = (saved: Fields, draft: Draft): string[] =>
  Object.entries(draft)
    .filter(
      ([name, { was, now }]) => name in saved && !same(saved[name], was) && !same(saved[name], now),
    )
    .map(([name]) => name);

/** They have seen what somebody else made of it, and want their own. */
export const keepMine = (draft: Draft, saved: Fields, name: string): Draft => {
  const [mine, theirs] = [draft[name], saved[name]];
  return mine === undefined || theirs === undefined
    ? draft
    : { ...draft, [name]: { was: theirs, now: mine.now } };
};

/** What each field was made into. */
export const madeOf = (draft: Draft): Fields =>
  Object.fromEntries(Object.entries(draft).map(([name, { now }]) => [name, now]));

/**
 * What is left once these changes were made. A field that was changed again while they were on their
 * way stays, and rests on what the server has made of it.
 */
export const afterSaving = (draft: Draft, sent: Partial<Fields>, saved: Fields): Draft =>
  Object.fromEntries(
    Object.entries(draft).flatMap(([name, { was, now }]) => {
      if (same(now, saved[name]) || (name in sent && same(now, sent[name]))) return [];
      return [[name, { was: name in sent ? (saved[name] ?? was) : was, now }]];
    }),
  );

export const without = (draft: Draft, name: string): Draft => {
  const { [name]: _, ...rest } = draft;
  return rest;
};

/** `{"oidc.pkce_required": true}` as the API takes it: `{"oidc": {"pkce_required": true}}`. */
export const nested = (fields: Partial<Fields>): Record<string, unknown> => {
  const whole: Record<string, unknown> = {};
  for (const [name, value] of Object.entries(fields)) {
    const parts = name.split(".");
    const last = parts.pop() ?? name;
    let at = whole;
    for (const part of parts) {
      at[part] ??= {};
      at = at[part] as Record<string, unknown>;
    }
    at[last] = value;
  }
  return whole;
};

/** The settings in what the API sent that a page has no place for, by the names of the API. */
export const unknownIn = (thing: object, known: readonly string[], within = ""): string[] =>
  Object.entries(thing).flatMap(([name, value]) => {
    const whole = `${within}${name}`;
    if (known.includes(whole) || value === null) return [];
    const holds = typeof value === "object" && !Array.isArray(value);
    return holds ? unknownIn(value, known, `${whole}.`) : [whole];
  });
