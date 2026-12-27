import type { Problem } from "../lib/problem.ts";

/*
 * What the API says to do speaks to a program: it names requests to send. Here is what to do for
 * someone in front of a page. What is not here keeps the API's own words, unless they name a
 * request. Those of one area are in its `area.ts`.
 */
const fixes: Record<string, string> = {
  not_signed_in: "Sign in again to go on.",
  sign_in_missing: "Sign in again to go on.",
  sign_in_again: "You come back to this page. Then make the change once more.",
  not_permitted: "Ask someone who is an admin here to do it, or to give you the role.",
  organization_not_found: "Go to Home. If you were expecting it here, ask an admin of it.",
  version_old: "Look at what it is now, and save again.",
  removed_meanwhile: "Load the page again to see what is there now.",
  made_and_removed: "Add it again to make a new one.",
  idempotency_key_reused: "Add it again.",
};

export const addFixes = (more: Record<string, string>): void => {
  Object.assign(fixes, more);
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
