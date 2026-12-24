import { describe, expect, test } from "bun:test";
import { ProblemError, toProblem } from "./problem.ts";

describe("toProblem", () => {
  const sent = { code: "name_taken", title: "Already used", detail: "d", field: "name" };

  test("keeps what the server said", () => {
    expect(toProblem(sent)).toMatchObject(sent);
    expect(toProblem(new ProblemError(sent))).toEqual(sent);
  });

  test("never shows the words of an error it does not know, which may hold a secret", () => {
    for (const thrown of [new Error("token abc123"), "abc123", { message: "abc123" }, null]) {
      const problem = toProblem(thrown);
      expect(problem.code).toBe("unexpected");
      expect(JSON.stringify(problem)).not.toContain("abc123");
    }
  });

  test("says when no answer came at all", () => {
    expect(toProblem(new TypeError("Failed to fetch")).code).toBe("unreachable");
  });
});
