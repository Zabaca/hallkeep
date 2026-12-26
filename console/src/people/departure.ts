import type { Answer, Path } from "../api/client.ts";
import { type Read, useRead } from "../api/read.ts";

/*
 * The report on somebody who leaves, which Hallkeep writes: what would happen before, and what did
 * after. The shape is that of ticket "leaving"; once the API's description has it, these types give
 * way to those of `schema.ts`.
 */

type Who = Answer<"get", "/people/{person}">;

interface Short {
  id: string;
  name: string;
  title: string;
}

export interface LeftApp extends Short {
  /**
   * False when it is gone or closed to this organization; the title is what it was called. Null when
   * that could not be read.
   */
  is_here: boolean | null;
  launch_address: string | null;
  /** Empty when it had been taken before, and saying nothing when `unread` has `access`. */
  access: { id: string; group: Short | null; role: string | null }[];
  /** Null when there is no sign-in since `log_since`, or when `unread` has `apps_opened`. */
  last_opened_at: string | null;
  /** `unknown` when it could not be read. */
  sign_ins: { state: string; at: string | null; why: string | null };
  front_check: boolean;
  /** `by_hand`, and later other words. */
  account: string;
}

export interface Departure {
  person: { id: string; name: string; address: string };
  /** These four are null before it happens. */
  at: string | null;
  by: { kind: string; id: string | null; name: string | null } | null;
  tokens_until: string | null;
  kept_until: string | null;
  roles: Who["roles"];
  groups: Short[];
  apps: LeftApp[];
  keys: { id: string; agent: { id: string; name: string } }[];
  invitations: { id: string; address: string }[];
  files: string[];
  log_since: string;
  /** What could not be read in time. Empty: the report is complete. */
  unread: string[];
}

const PATH = "/people/{person}/departure" as Path<"get">;

/** What would happen with `before`, and otherwise what did. */
export const useDeparture = (person: string, before: boolean): Read<Departure> =>
  useRead(
    PATH,
    { person } as never,
    (before ? { before: true } : undefined) as never,
  ) as unknown as Read<Departure>;

/** The agents whose keys stop, each once. */
export const agentsOf = (of: Departure): string[] => [
  ...new Set(of.keys.map((key) => key.agent.name)),
];
