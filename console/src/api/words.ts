import type { Problem } from "../lib/problem.ts";

/*
 * What the API says to do speaks to a program: it names requests to send. Here is what to do for
 * someone in front of a page. What is not here keeps the API's own words, unless they name a
 * request.
 */
const fixes: Record<string, string> = {
  not_signed_in: "Sign in again to go on.",
  sign_in_missing: "Sign in again to go on.",
  not_permitted: "Ask someone who is an admin here to do it, or to give you the role.",
  organization_not_found: "Go to Home. If you were expecting it here, ask an admin of it.",
  person_not_found: "They may have left meanwhile. Find them again by their name.",
  group_not_found: "It may have been removed meanwhile. Look in the list of groups.",
  app_not_found: "It may have been removed meanwhile. Look in the list of apps.",
  access_not_found: "It may have been taken away meanwhile. Load the page again.",
  not_in_group: "There is nothing to take away. Someone may have done it meanwhile.",
  version_old: "Look at what it is now, and save again.",
  removed_meanwhile: "Load the page again to see what is there now.",
  nobody_has_access: "Give a group or a person access to it.",
};

const speaksToPrograms = /\/api\/v1|"hallkeep |If-Match|Idempotency-Key|Authorization:/;

const fixOf = (code: string, fix: string | undefined): string | undefined => {
  const ours = fixes[code];
  if (ours !== undefined) return ours;
  return fix !== undefined && speaksToPrograms.test(fix) ? undefined : fix;
};

export const inOurWords = (problem: Problem): Problem => ({
  ...problem,
  fix: fixOf(problem.code, problem.fix),
  faults: problem.faults?.map((fault) => ({ ...fault, fix: fixOf(fault.code, fault.fix) ?? "" })),
});
