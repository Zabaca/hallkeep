import type { Answer } from "../api/client.ts";
import type { Organization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { keepDraft, keptDraft } from "../save/kept.ts";

/* The report on somebody who leaves, which Hallkeep writes: what would end before, and what did after. */

export type Departure = Answer<"get", "/people/{person}/departure">;
export type LeftApp = Departure["apps"][number];

/** What would happen with `before`, and otherwise what did. */
export const useDeparture = (person: string, before: boolean) =>
  useRead("/people/{person}/departure", { person }, before ? { before: true } : undefined);

/*
 * Hallkeep can end a membership and fail to write the report down. Then the answer to the end is the
 * only report there is, so the tab holds on to it, as it does to what was typed and not saved.
 */

interface Only {
  report: Departure;
  /** When the membership ended, as the person says. Who came back and left again has another report. */
  ended?: string | undefined;
}

/** For a browser that keeps nothing. */
const held = new Map<string, Only>();

const named = (person: string) => `departure.${person}`;
const heldAs = (of: Organization, person: string) => `${of.caller.id}:${of.id}:${person}`;

export const keepOnly = (of: Organization, report: Departure, ended?: string): void => {
  const only: Only = { report, ended };
  held.set(heldAs(of, report.person.id), only);
  keepDraft(of, named(report.person.id), only as never);
};

/** The one that the tab has of this end of their membership. */
export const onlyOf = (
  of: Organization,
  person: string,
  ended: string | null,
): Departure | undefined => {
  const only =
    held.get(heldAs(of, person)) ?? (keptDraft(of, named(person)) as unknown as Partial<Only>);
  // As the person was read after the end, or as the report says when that read failed. The times are
  // compared as instants: the two are written with different precision.
  const when = only.ended ?? only.report?.at ?? undefined;
  if (when !== undefined && Date.parse(when) !== Date.parse(ended ?? "")) return undefined;
  return only.report;
};

/** The agents whose requests are over, each once. */
export const askersOf = (of: Departure): string[] => [
  ...new Set(of.requests.map((one) => one.agent.name)),
];

/** The agents whose keys stop, each once. */
export const agentsOf = (of: Departure): string[] => [
  ...new Set(of.keys.map((key) => key.agent.name)),
];
