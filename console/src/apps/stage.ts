/*
 * What this moment needs on an app's page. One of these leads the page, and what it does not need is
 * folded or below.
 */

import type { components } from "../api/schema.ts";
import type { SignIns } from "./standing.ts";

export type Explanation = components["schemas"]["Explanation"];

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
  /** Nobody has got in, and nothing is in the way that is known of: it is being set up. */
  | { is: "new" }
  /** A try of the reader's own stopped, or the last that the app asked for was wrong. */
  | { is: "stuck"; seen: Explanation }
  | { is: "stuck"; reference: string; since: string | null }
  /** Somebody was sent on to it, and it never came for them. */
  | { is: "unfinished" }
  | { is: "again"; after: Again }
  | { is: "works"; just: boolean; at: string | null }
  /** Not known: changed since anybody got in, too long ago, or not the reader's to know. */
  | { is: "unknown" };

export const stageOf = ({
  enabled,
  nowhere,
  seen,
  gotIn,
  again,
  signIns,
  worked,
  added,
}: {
  enabled: boolean;
  nowhere: boolean;
  /** What came of the reader's own try, watched on this page. */
  seen: Explanation | undefined;
  /** When they got in on that try, where something was stopped after. */
  gotIn?: string | undefined;
  again: Again | undefined;
  signIns: SignIns | undefined;
  /** Whether anybody ever got in, as far as is known. */
  worked: boolean;
  /** Whether it was added here just now. */
  added: boolean;
}): Stage => {
  if (!enabled) return { is: "off" };
  if (nowhere) return { is: "nowhere" };
  if (gotIn !== undefined) return { is: "works", just: true, at: gotIn };
  if (seen !== undefined && isIn(seen)) return { is: "works", just: true, at: seen.at };
  if (seen?.outcome === "stopped") return { is: "stuck", seen };
  if (again !== undefined) return { is: "again", after: again };
  switch (signIns?.state) {
    case "works":
      return { is: "works", just: false, at: signIns.last_at };
    case "stopped":
      // Of an app that nobody got into, anybody's request would do it: it is still being set up.
      if (!worked) return { is: "new" };
      return signIns.reference === null
        ? { is: "unfinished" }
        : { is: "stuck", reference: signIns.reference, since: signIns.stopped_since };
    case "never_tried":
      return { is: "new" };
    default:
      return added || (signIns !== undefined && !worked) ? { is: "new" } : { is: "unknown" };
  }
};
