import { words } from "./problem.words.ts";

/** One of the things that are wrong with what was sent. */
export interface Fault {
  /** Such as `oidc.redirect_addresses[0]`. */
  field: string;
  code: string;
  detail: string;
  fix: string;
}

/** What went wrong, as the API says it. */
export interface Problem {
  /** Stable, for programs and for searching. */
  code: string;
  title: string;
  detail: string;
  /** What to do about it. */
  fix?: string | undefined;
  /** The one field that is wrong, when one is. */
  field?: string | undefined;
  /** Everything that is wrong, when it is about what was sent. */
  faults?: readonly Fault[] | undefined;
  /** What whoever runs Hallkeep finds it by. */
  reference?: string | undefined;
}

export class ProblemError extends Error {
  readonly problem: Problem;
  constructor(problem: Problem) {
    super(problem.title);
    this.name = "ProblemError";
    this.problem = problem;
  }
}

const text = (value: unknown): string | undefined =>
  typeof value === "string" && value !== "" ? value : undefined;

const toFault = (value: unknown): Fault[] => {
  if (typeof value !== "object" || value === null) return [];
  const { field, code, detail, fix } = value as Record<string, unknown>;
  const whole = [field, code, detail, fix].every((one) => typeof one === "string");
  return whole ? [{ field, code, detail, fix } as Fault] : [];
};

/** What the API sent in place of an answer. Nothing when it is not in the form of a problem. */
export const fromBody = (value: unknown): Problem | undefined => {
  if (typeof value !== "object" || value === null) return undefined;
  const body = value as Record<string, unknown>;
  const code = text(body["code"]);
  const title = text(body["title"]);
  if (code === undefined || title === undefined) return undefined;
  return {
    code,
    title,
    detail: text(body["detail"]) ?? "",
    fix: text(body["fix"]),
    field: text(body["field"]),
    faults: Array.isArray(body["faults"]) ? body["faults"].flatMap(toFault) : undefined,
    reference: text(body["reference"]),
  };
};

/**
 * Anything thrown, as a problem a person can read. The message of an unknown error is not
 * shown: it was not written for a reader and may hold a secret.
 */
export const toProblem = (thrown: unknown): Problem => {
  if (thrown instanceof ProblemError) return thrown.problem;
  const sent = fromBody(thrown);
  if (sent !== undefined) return sent;
  // fetch() rejects with a TypeError when no answer came back at all.
  return thrown instanceof TypeError ? words.unreachable : words.unexpected;
};

/** Whether nobody can say that what was asked for was not done: no answer came, or the API was broken off. */
export const mayBeDone = ({ code }: Pick<Problem, "code">): boolean =>
  /^(unreachable|took_too_long|database_interrupted)$/.test(code);

/** Whether a fault is about this field, one of its lines, or a part of it. */
const isAt = (fault: string, field: string): boolean =>
  fault === field || (fault.startsWith(field) && "[.".includes(fault.charAt(field.length)));

/** What is wrong with one field, in place of what is wrong with all of what was sent. */
export const atField = (problem: Problem, field: string): Problem | undefined => {
  const faults = (problem.faults ?? []).filter((fault) => isAt(fault.field, field));
  const [first] = faults;
  if (first === undefined) return problem.field === field ? problem : undefined;
  const { reference } = problem;
  if (faults.length > 1) {
    return { code: first.code, title: words.several(faults.length), detail: "", faults, reference };
  }
  const line = /\[(\d+)\]$/.exec(first.field)?.[1];
  const title = line === undefined ? first.detail : words.line(Number(line) + 1, first.detail);
  return { code: first.code, title, detail: "", fix: first.fix, reference };
};

/** What is left of a problem once each of these fields has shown its own part. */
export const besides = (problem: Problem, fields: readonly string[]): Problem | undefined => {
  if (problem.faults === undefined || problem.faults.length === 0) {
    return problem.field !== undefined && fields.includes(problem.field) ? undefined : problem;
  }
  const faults = problem.faults.filter(
    (fault) => !fields.some((field) => isAt(fault.field, field)),
  );
  return faults.length === 0 ? undefined : { ...problem, faults };
};
