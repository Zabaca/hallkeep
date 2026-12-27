import { describe, expect, test } from "bun:test";
import { inReach, rankOf } from "./roles.ts";

describe("roles", () => {
  test("someone without a role is a member", () => {
    expect(rankOf([])).toBe(0);
  });

  test("the highest one counts", () => {
    expect(rankOf(["member", "admin", "auditor"])).toBe(rankOf(["admin"]));
  });

  test("a role above one's own is out of reach, also beside lower ones", () => {
    expect(inReach("admin", ["member", "owner"])).toBe(false);
    expect(inReach("admin", ["admin"])).toBe(true);
    expect(inReach("helper", ["admin"])).toBe(false);
    expect(inReach("owner", ["owner"])).toBe(true);
  });
});
