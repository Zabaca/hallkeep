import { describe, expect, test } from "bun:test";
import { atField, besides, ProblemError, toProblem } from "./problem.ts";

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

describe("a problem with several faults", () => {
  const fault = (field: string) => ({ field, code: "value_wrong", detail: `d ${field}`, fix: "f" });
  const sent = {
    code: "request_wrong",
    title: "The request cannot be taken as it is",
    detail: "Three things are wrong with it.",
    fix: "Put them right.",
    faults: [fault("title"), fault("oidc.redirect_addresses[1]"), fault("oidc.x"), { field: 1 }],
  };
  const problem = toProblem(sent);

  test("is told at each field it is about", () => {
    expect(problem.faults).toHaveLength(3);
    expect(atField(problem, "title")?.title).toBe("d title");
    expect(atField(problem, "oidc.redirect_addresses")?.title).toBe(
      "Line 2: d oidc.redirect_addresses[1]",
    );
    expect(atField(problem, "oidc")?.faults).toHaveLength(2);
    expect(atField(problem, "tit")).toBeUndefined();
    expect(atField(problem, "name")).toBeUndefined();
  });

  test("and what no field shows is told by itself", () => {
    expect(besides(problem, ["title"])?.faults).toHaveLength(2);
    expect(besides(problem, ["title", "oidc"])).toBeUndefined();
    expect(besides(problem, [])).toEqual(problem);
    const one = { ...sent, faults: undefined, field: "name" };
    expect(besides(one, ["name"])).toBeUndefined();
    expect(besides(one, ["title"])).toEqual(one);
  });
});
