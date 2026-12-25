// Holds what the suite found against expected.json. Whatever is not exactly as it says there is wrong,
// better or worse: a module that is missing or new, a result, a line, or what a line names.

import type { Entry } from "./suite.ts";

/** A WARNING or FAILURE of one condition: what the suite writes of it, but for ids and times. */
export interface Line {
  result: string;
  src: string;
  msg: string;
  /** Whatever else is in the line, such as the claims that were missed. */
  [detail: string]: unknown;
}

/** Something that the suite does not simply pass, and why that is right. */
export interface Reason {
  /** WARNING, FAILED, REVIEW or SKIPPED. */
  result: string;
  why: string;
  lines?: Line[];
  /** For REVIEW: the heading that the picture has to show, which is what a person would look for. */
  shows?: string;
}

/** What is expected of each module of each plan. */
export type Expected = Record<string, Record<string, "PASSED" | Reason>>;

/** What became of a module. */
export interface Ran {
  plan: string;
  module: string;
  /** What the suite says of it, or how far it came when it did not end. */
  result: string;
  log: Entry[];
  /** The headings of the pictures that the suite was given. */
  pictures: string[];
}

export interface Row {
  plan: string;
  module: string;
  result: string;
  wrong: string[];
  why: string;
}

/** Every module that ran, and after those every one that is expected and did not. `only` is what the
 * names of the modules that were asked for have in them. */
export function judge(expected: Expected, ran: Ran[], only = ""): Row[] {
  const seen = new Set<string>();
  const rows = ran.map((one) => {
    const { plan, module, result } = one;
    const wanted = expected[plan]?.[module];
    const wrong = wanted === undefined ? ["it is new, and not expected"] : compare(wanted, one);
    const name = `${plan} ${module}`;
    if (seen.has(name)) wrong.push("it ran twice");
    seen.add(name);
    return { plan, module, result, wrong, why: typeof wanted === "object" ? wanted.why : "" };
  });
  for (const [plan, modules] of Object.entries(expected)) {
    for (const module of Object.keys(modules)) {
      if (!module.includes(only) || seen.has(`${plan} ${module}`)) continue;
      rows.push({ plan, module, result: "", wrong: ["it is expected and did not run"], why: "" });
    }
  }
  return rows;
}

function compare(wanted: "PASSED" | Reason, ran: Ran): string[] {
  const { result, lines = [], shows } = wanted === "PASSED" ? { result: wanted } : wanted;
  const wrong: string[] = [];
  if (ran.result !== result) wrong.push(`it ended as ${ran.result} and not as ${result}`);

  const left = lines.map(written);
  for (const entry of ran.log) {
    if (entry.result !== "WARNING" && entry.result !== "FAILURE") continue;
    const line = written(entry);
    const at = left.indexOf(line);
    if (at < 0) wrong.push(`not expected: ${line}`);
    else left.splice(at, 1);
  }
  wrong.push(...left.map((line) => `expected and not there: ${line}`));
  // Such an end is judged by its lines, so one without any has not been judged.
  const told = { WARNING: "WARNING", FAILED: "FAILURE" }[ran.result];
  if (told && !ran.log.some((entry) => entry.result === told)) {
    wrong.push(`it ended as ${ran.result}, and no line says why`);
  }

  if (ran.result === "REVIEW" && ran.pictures.length === 0) wrong.push("there is no picture");
  for (const heading of ran.pictures) {
    if (heading !== shows) wrong.push(`the picture shows "${heading}" and not "${shows}"`);
  }
  return wrong;
}

/** What differs from run to run, or says nothing of Hallkeep. */
const PASSING = ["_id", "testId", "testOwner", "time", "blockId", "requirements", "upload"];

/** The one condition that writes down a whole ID token, which is another each time. */
const HOLDS_TOKEN = "EnsureIdTokenDoesNotContainNonRequestedClaims";

/** A line in one form: names in order, and lists too, since the suite's have none. Of an ID token that
 * it holds, the names of the claims are kept. */
function written(line: object): string {
  const kept = Object.entries(line).filter(([name]) => !PASSING.includes(name));
  const { supplied, ...rest } = Object.fromEntries(kept);
  const isToken =
    rest["src"] === HOLDS_TOKEN &&
    supplied !== null &&
    typeof supplied === "object" &&
    !Array.isArray(supplied);
  const told = isToken ? Object.keys(supplied) : supplied;
  return JSON.stringify(inOrder(supplied === undefined ? rest : { ...rest, supplied: told }));
}

function inOrder(value: unknown): unknown {
  if (Array.isArray(value)) {
    const each = value.map((one) => JSON.stringify(inOrder(one)));
    return each.sort().map((one) => JSON.parse(one));
  }
  if (value === null || typeof value !== "object") return value;
  const sorted = Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1));
  return Object.fromEntries(sorted.map(([name, one]) => [name, inOrder(one)]));
}
