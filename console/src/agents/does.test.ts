import { describe, expect, test } from "bun:test";
import { doing, endsSoon, lessened, mostOf, sameReach } from "./does.ts";

const key = (id: string, does: "auditor" | "admin" | null, apps: [] | null = null) => ({
  id,
  does,
  apps,
});

describe("what a key does", () => {
  test("each role is said, and none is nothing", () => {
    expect(doing({ does: null })).toBe("nothing");
    expect(doing({ does: "auditor" })).toBe("reads");
    expect(doing({ does: "helper" })).toBe("recovers");
    expect(doing({ does: "admin" })).toBe("changes");
    expect(doing({ does: "owner" })).toBe("all");
  });

  test("less than the role counts only for a key that was not made to read", () => {
    expect(lessened({ does: "auditor", role: "admin", read_only: false })).toBe(true);
    expect(lessened({ does: "auditor", role: "admin", read_only: true })).toBe(false);
    expect(lessened({ does: "admin", role: "admin", read_only: false })).toBe(false);
    expect(lessened({ does: null, role: "admin", read_only: false })).toBe(false);
  });
});

describe("the key that says what an agent can do", () => {
  test("the one that does the most, then one for all apps, then the newest", () => {
    expect(mostOf([key("3", "auditor"), key("1", "admin")])?.id).toBe("1");
    expect(mostOf([key("2", "admin", []), key("1", "admin")])?.id).toBe("1");
    expect(mostOf([key("1", "admin"), key("2", "admin")])?.id).toBe("2");
    expect(mostOf([key("9", null), key("1", "auditor")])?.id).toBe("1");
    expect(mostOf([])).toBeUndefined();
  });
});

describe("a key that ends soon", () => {
  const now = new Date("2027-01-10T12:00:00Z");
  test.each([
    ["2027-01-12T12:00:00Z", true],
    ["2027-01-23T11:00:00Z", true],
    ["2027-01-25T12:00:00Z", false],
  ])("%s: %p", (at, soon) => {
    expect(endsSoon(at, now)).toBe(soon);
  });
});

test("a key takes the place of one that was made to do the same, and no other", () => {
  const app = (id: string) => ({ id, name: id, title: id });
  const admin = { role: "admin" as const, read_only: false, apps: null };
  expect(sameReach(admin, admin)).toBe(true);
  expect(sameReach(admin, { ...admin, apps: [app("a")] })).toBe(false);
  expect(sameReach(admin, { ...admin, read_only: true })).toBe(false);
  expect(
    sameReach({ ...admin, apps: [app("a"), app("b")] }, { ...admin, apps: [app("b"), app("a")] }),
  ).toBe(true);
});
