import type { Organization } from "../api/organization.ts";

/*
 * What there was when somebody was made to leave. The API does not say afterwards which groups and
 * apps they had, so the page that ends a membership writes it down for the report, in this tab.
 */

export interface Report {
  /** When the membership ended, as the API answered. */
  at: string;
  groups: string[];
  apps: { id: string; title: string }[];
  roles: string[];
  /** The agents with a key that does less or nothing from now on. */
  agents: string[];
}

const keyOf = (of: Organization, person: string) =>
  `hallkeep:left:${of.caller.id}:${of.id}:${person}`;

export const keepReport = (of: Organization, person: string, report: Report): void => {
  try {
    sessionStorage.setItem(keyOf(of, person), JSON.stringify(report));
  } catch {
    // Then the report has less to say after the page is loaded again.
  }
};

/** Of this ending, and of no earlier one. */
export const reportOf = (of: Organization, person: string, at: string): Report | undefined => {
  try {
    const kept = JSON.parse(sessionStorage.getItem(keyOf(of, person)) ?? "null") as Report | null;
    return kept?.at === at ? kept : undefined;
  } catch {
    return undefined;
  }
};
