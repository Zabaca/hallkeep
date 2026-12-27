import type { Key } from "./does.ts";
import type { KeyToAdd } from "./keys.ts";

/*
 * A new key starts as the one that it stands for, also when that one no longer works. It never does
 * more, unless whoever makes it chose that on the form.
 */

const DAY = 24 * 60 * 60 * 1000;

export interface Start {
  may: "reads" | "agent";
  apps: readonly string[];
  days: string;
}

type Like = Pick<Key, "role" | "read_only" | "apps" | "created_at" | "expires_at">;

/** Every app that it was for has been removed since. */
export const appsGone = (of: Pick<Key, "apps">): boolean => of.apps?.length === 0;

/** How many days it was made to work, as the API takes it. */
export const madeFor = (of: Pick<Key, "created_at" | "expires_at">): number => {
  const days = (new Date(of.expires_at).getTime() - new Date(of.created_at).getTime()) / DAY;
  return Math.min(365, Math.max(1, Math.round(days)));
};

/** Without a key to go by, it only reads. */
export const startsAs = (like: Like | undefined, usual: string): Start => {
  if (like === undefined) return { may: "reads", apps: [], days: usual };
  const only = like.role === "auditor" || like.read_only || appsGone(like);
  const apps = like.apps?.map((app) => app.id) ?? [];
  return { may: only ? "reads" : "agent", apps, days: String(madeFor(like)) };
};

/** What is asked for, of an agent with this name whose role is `auditor` or more. */
export const askedFor = (
  agent: { name: string; role: string },
  like: Like | undefined,
  chosen: Start,
): KeyToAdd => {
  const auditor = agent.role === "auditor";
  const reads = auditor || chosen.may === "reads";
  // Who is for no app that is left stays so while it only reads: an empty list is not every app.
  const narrowed = chosen.apps.length > 0 || (reads && like !== undefined && appsGone(like));
  return {
    agent: agent.name,
    ...(reads && !auditor ? { read_only: true } : {}),
    ...(narrowed ? { apps: [...chosen.apps] } : {}),
    expires_in_days: Number(chosen.days),
  };
};
