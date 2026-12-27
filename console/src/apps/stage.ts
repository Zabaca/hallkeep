/*
 * What this moment needs on an app's page. One of these leads the page, and what it does not need is
 * folded or below.
 */

import type { components } from "../api/schema.ts";

export type Explanation = components["schemas"]["Explanation"];
/** Whether an app gets people in, as the API says it. */
export type SignIns = components["schemas"]["AppSignIns"];

/** Whether they are in, and the app has what it came for. */
export const isIn = (one: Explanation): boolean =>
  one.outcome === "opened" && one.steps.some((s) => s.step === "fetched" && s.state === "done");

/**
 * What the reader did about it here, after which there is one thing to do: open the app. A mend
 * that added an address says which.
 */
export type Again = { mended: true; address?: string | undefined } | { mended: false };

export type Stage =
  | { is: "off" }
  /** Neither a front check nor an address to come back to. */
  | { is: "nowhere" }
  /** Nobody has ever got in: it is being set up. `tried` once somebody has come to it. */
  | { is: "new"; tried: boolean }
  /** A try of the reader's own stopped, or an app that worked does not any more. */
  | { is: "stuck"; seen: Explanation }
  | { is: "stuck"; reference: string; since: string | null }
  /** Stopped with nothing to explain it by: it was sent somebody and never came for them. */
  | { is: "unfinished" }
  | { is: "again"; after: Again }
  /** `seen` of a try of the reader's own that the app came for. */
  | { is: "works"; just: boolean; at: string | null; seen?: Explanation }
  /** Nobody of the organization got in since it was set in another way, which is usual. */
  | { is: "changed"; since: string }
  /** The last sign-ins came to nothing, which wants a look. */
  | { is: "doubtful"; times: number; since: string; reference: string | null }
  /** Not known: too long ago, or not the reader's to know. */
  | { is: "unknown" };

export const stageOf = ({
  enabled,
  nowhere,
  seen,
  gotIn,
  again,
  signIns,
}: {
  enabled: boolean;
  nowhere: boolean;
  /** What came of the reader's own try, watched on this page. */
  seen: Explanation | undefined;
  /** When they got in on that try, where something was stopped after. */
  gotIn?: string | undefined;
  again: Again | undefined;
  /** None for a reader who is not told. */
  signIns: SignIns | undefined;
}): Stage => {
  if (!enabled) return { is: "off" };
  if (nowhere) return { is: "nowhere" };
  if (gotIn !== undefined) return { is: "works", just: true, at: gotIn };
  if (seen !== undefined && isIn(seen)) return { is: "works", just: true, at: seen.at, seen };
  if (seen?.outcome === "stopped") return { is: "stuck", seen };
  if (again !== undefined) return { is: "again", after: again };
  if (signIns === undefined) return { is: "unknown" };
  const { state, ever_worked, reference, why, why_since } = signIns;
  if (state === "works") return { is: "works", just: false, at: signIns.last_at };
  // Of an app that nobody got into, anybody's request can be what went wrong last.
  if (!ever_worked) return { is: "new", tried: state !== "never_tried" };
  if (state === "stopped") {
    return reference === null
      ? { is: "unfinished" }
      : { is: "stuck", reference, since: signIns.stopped_since };
  }
  if (why === "changed" && why_since !== null) return { is: "changed", since: why_since };
  return why === "unfinished" && why_since !== null
    ? { is: "doubtful", times: signIns.unfinished ?? 0, since: why_since, reference }
    : { is: "unknown" };
};
