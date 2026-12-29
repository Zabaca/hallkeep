import type { Organization } from "../api/organization.ts";
import type { Departure } from "./departure.ts";
import { words } from "./Left.words.ts";

/** Who did something in a report, by the name to say it with. Nothing when nobody can be named. */
export const makerOf = (
  organization: Organization,
  by: NonNullable<Departure["by"]>,
  onPaper: boolean,
): string | undefined => {
  if (!onPaper && by.id === organization.caller.id) return words.you;
  if (by.kind === "operator") return words.operator;
  return by.name ?? undefined;
};
