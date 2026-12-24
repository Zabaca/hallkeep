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

/** Drops the drafts of everyone who is none of these. */
export const dropDraftsOfOthers = (callers: readonly string[]): void => {
  for (const key of Object.keys(sessionStorage)) {
    if (!key.startsWith(PREFIX)) continue;
    const mine = callers.some((caller) => key.startsWith(`${PREFIX}${caller}:`));
    if (!mine) sessionStorage.removeItem(key);
  }
};
