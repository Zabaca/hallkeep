import type { components } from "../api/schema.ts";
import { rankOf } from "../people/roles.ts";

export type Key = components["schemas"]["Key"];

/** What a key lets its holder do at this moment. */
export type Doing = "nothing" | "reads" | "recovers" | "changes" | "all";

export const doing = (key: Pick<Key, "does">): Doing => {
  switch (key.does) {
    case "owner":
      return "all";
    case "admin":
      return "changes";
    case "helper":
      return "recovers";
    case "auditor":
      return "reads";
    default:
      return "nothing";
  }
};

/** Less than its agent's role, though it was not made to only read: whoever made it may do less now. */
export const lessened = (key: Pick<Key, "does" | "role" | "read_only">): boolean =>
  !key.read_only && key.does !== null && rankOf([key.does]) < rankOf([key.role]);

/**
 * Of the keys that work, the one that says what the agent can do: the one that does the most now, one
 * for all apps before one for some, and of equals the newest. The list of agents picks the same way.
 */
export const mostOf = <K extends Pick<Key, "id" | "does" | "apps">>(
  keys: readonly K[],
): K | undefined => {
  const does = (key: K) => (key.does === null ? -1 : rankOf([key.does]));
  const all = (key: K) => Number(key.apps === null);
  return [...keys].sort(
    (a, b) => does(b) - does(a) || all(b) - all(a) || (a.id < b.id ? 1 : -1),
  )[0];
};

/** A key that ends within two weeks is worth a new one now. */
export const endsSoon = (expiresAt: string, now = new Date()): boolean =>
  new Date(expiresAt).getTime() - now.getTime() < 14 * 24 * 60 * 60 * 1000;
