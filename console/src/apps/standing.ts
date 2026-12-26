/*
 * How an app stands, as far as the audit log says. The API has no one answer to this yet, so it is
 * read from what happened: since the app was last changed, did anybody get in, and was the last thing
 * that it asked for right.
 */

export interface Happening {
  kind: string;
  at: string;
  reference: string | null;
  actor: { id: string | null; name: string | null };
}

/** After one of these, what worked before says nothing of now. */
const CHANGES = new Set([
  "app_changed",
  "app_secret_made",
  "front_check_added",
  "front_check_changed",
  "proxy_key_made",
]);

export type Standing =
  /** Nobody has opened it, or not since it was changed. */
  | { state: "untried"; changed: string | undefined; openedBefore: boolean }
  /** Somebody was let in and sent on to it, and nothing was wrong since. */
  | { state: "opened"; at: string; by: { id: string; name: string } | undefined }
  /** The last thing that it asked for was wrong. */
  | { state: "wrong"; since: string; reference: string | null; openedBefore: boolean };

/** `log` is what happened to one app, the newest first. */
export const standingOf = (log: readonly Happening[]): Standing => {
  const changedAt = log.findIndex((one) => CHANGES.has(one.kind));
  const lately = changedAt === -1 ? log : log.slice(0, changedAt);
  const openedBefore = log.some((one) => one.kind === "app_opened");
  const told = lately.filter((one) => ["app_opened", "app_request_refused"].includes(one.kind));
  const [last] = told;
  if (last === undefined) {
    return { state: "untried", changed: log[changedAt]?.at, openedBefore };
  }
  if (last.kind === "app_opened") {
    const { id, name } = last.actor;
    const by = id === null ? undefined : { id, name: name ?? "" };
    return { state: "opened", at: last.at, by };
  }
  // Since when: the first of those that are wrong one after the other.
  const opened = told.findIndex((one) => one.kind === "app_opened");
  const run = opened === -1 ? told : told.slice(0, opened);
  return {
    state: "wrong",
    since: (run.at(-1) ?? last).at,
    reference: last.reference,
    openedBefore,
  };
};
