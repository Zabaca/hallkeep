import { words } from "./problem.words.ts";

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
  /** Finds the entry in the audit log. */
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

const fromBody = (value: unknown): Problem | undefined => {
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
