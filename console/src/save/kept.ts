import type { Organization } from "../api/organization.ts";
import type { Draft } from "./draft.ts";

/*
 * Drafts are kept in the browser's tab, so that they are there again after signing in, after loading
 * the page again and after a look at another page. They are of one person: someone else who signs in
 * in the same tab gets none of them. A secret is never put in a form that keeps a draft.
 */

const PREFIX = "hallkeep:draft:";

const keyOf = (of: Organization, name: string) => `${PREFIX}${of.caller.id}:${of.id}:${name}`;

export const keptDraft = (of: Organization, name: string): Draft => {
  try {
    return JSON.parse(sessionStorage.getItem(keyOf(of, name)) ?? "{}") as Draft;
  } catch {
    return {};
  }
};

export const keepDraft = (of: Organization, name: string, draft: Draft): void => {
  const key = keyOf(of, name);
  try {
    if (Object.keys(draft).length === 0) sessionStorage.removeItem(key);
    else sessionStorage.setItem(key, JSON.stringify(draft));
  } catch {
    // A browser that keeps nothing still has the form as long as the page is open.
  }
};

const onceKeyOf = (of: Organization, name: string) => `${keyOf(of, name)}#once`;

/**
 * What goes with each try to create the same thing, so that it is created once. Kept with the draft,
 * because the answer can be lost along with the page.
 */
export const onceFor = (of: Organization, name: string, what: string): string => {
  const key = onceKeyOf(of, name);
  try {
    const kept = JSON.parse(sessionStorage.getItem(key) ?? "{}") as {
      what?: string;
      once?: string;
    };
    if (kept.what === what && kept.once !== undefined) return kept.once;
  } catch {
    // Then this is the first try.
  }
  const once = crypto.randomUUID();
  try {
    sessionStorage.setItem(key, JSON.stringify({ what, once }));
  } catch {
    // Then only the server can say that there is one of that name already.
  }
  return once;
};

export const forgetOnce = (of: Organization, name: string): void =>
  sessionStorage.removeItem(onceKeyOf(of, name));

const freeKeyOf = (of: Organization, name: string) => `${keyOf(of, name)}#free`;

/**
 * For a form that looks before it adds: whether what goes with this `once` was found free. When it
 * is sent again, what is found there may be what the first try made, and only the server can say.
 */
export const knownFree = (of: Organization, name: string, once: string): boolean => {
  try {
    return sessionStorage.getItem(freeKeyOf(of, name)) === once;
  } catch {
    return false;
  }
};

export const markFree = (of: Organization, name: string, once: string): void => {
  try {
    sessionStorage.setItem(freeKeyOf(of, name), once);
  } catch {
    // Then a second try finds what the first one made, and says that there is one of that name.
  }
};

/**
 * Which of these keys hold drafts of somebody else. An organization that wants another sign-in does
 * not say who the reader is there: what is kept for it stays, and nobody but its writer is shown it.
 */
export const keptByOthers = (
  keys: readonly string[],
  organizations: readonly { id: string; caller_id: string | null }[],
): string[] =>
  keys.filter((key) => {
    if (!key.startsWith(PREFIX)) return false;
    const [caller, id] = key.slice(PREFIX.length).split(":");
    const there = organizations.find((one) => one.id === id);
    return there === undefined || (there.caller_id !== null && there.caller_id !== caller);
  });

export const dropDraftsOfOthers = (
  organizations: readonly { id: string; caller_id: string | null }[],
): void => {
  for (const key of keptByOthers(Object.keys(sessionStorage), organizations)) {
    sessionStorage.removeItem(key);
  }
};
