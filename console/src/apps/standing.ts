/*
 * Whether an app gets people in. The API says it in one field of the app, `sign_ins`, and the pages
 * read that. While the program here does not say it yet, it is made of the app's entries in the log,
 * in the same shape: `fromLog` and `Happening` go once the field is there.
 */

export interface SignIns {
  state: "never_tried" | "works" | "stopped" | "not_known";
  /** When it last got somebody in. */
  last_at: string | null;
  /** Of the last that went wrong, for the explanation. */
  reference: string | null;
  stopped_since: string | null;
  /** Whether anybody ever got in, once the program says it. */
  ever_worked?: boolean;
}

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

const none = { last_at: null, reference: null, stopped_since: null };

/** `log` is what happened to one app, the newest first. */
export const fromLog = (log: readonly Happening[]): SignIns => {
  const changedAt = log.findIndex((one) => CHANGES.has(one.kind));
  const lately = changedAt === -1 ? log : log.slice(0, changedAt);
  const told = lately.filter((one) => ["app_opened", "app_request_refused"].includes(one.kind));
  const [last] = told;
  if (last === undefined) {
    const tried = log.some((one) => ["app_opened", "app_request_refused"].includes(one.kind));
    return { ...none, state: tried ? "not_known" : "never_tried" };
  }
  if (last.kind === "app_opened") return { ...none, state: "works", last_at: last.at };
  // Since when: the first of those that are wrong one after the other.
  const opened = told.findIndex((one) => one.kind === "app_opened");
  const run = opened === -1 ? told : told.slice(0, opened);
  return {
    ...none,
    state: "stopped",
    reference: last.reference,
    stopped_since: (run.at(-1) ?? last).at,
  };
};

/** What the API says of it, when it says it. */
export const signInsOf = (app: object): SignIns | undefined =>
  (app as { sign_ins?: SignIns | null }).sign_ins ?? undefined;

/** Who it last let in, as far as these entries go. */
export const lastIn = (log: readonly Happening[]): Happening | undefined =>
  log.find((one) => one.kind === "app_opened");
