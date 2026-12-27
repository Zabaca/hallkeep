import { describe, expect, test } from "bun:test";
import { filtersIn, queryOf, withFilter } from "./filters.ts";

describe("filters in the address", () => {
  test("are read from it, and what is empty says nothing", () => {
    expect(filtersIn("?who=person.abc&what=app_added&to=&open=x")).toEqual({
      who: "person.abc",
      kind: "app_added",
    });
  });

  test("changing one leaves the rest, also what is open", () => {
    const after = withFilter("http://h/console/o/audit-log?open=entry.1&who=person.a", "who", "");
    expect(after).toBe("http://h/console/o/audit-log?open=entry.1");
    expect(withFilter(after, "from", "2027-01-10")).toContain("from=2027-01-10");
  });

  test("go to the API by id, with the last day whole", () => {
    const query = queryOf({
      who: "agent.a1",
      about: "app.b2",
      from: "2027-01-10",
      to: "2027-01-10",
    });
    expect(query.actor).toBe("a1");
    expect(query.about).toEqual(["b2"]);
    const day = 24 * 60 * 60 * 1000;
    expect(Date.parse(query.until ?? "") - Date.parse(query.from ?? "")).toBeLessThanOrEqual(
      day + 60 * 60 * 1000,
    );
    expect(Date.parse(query.until ?? "")).toBeGreaterThan(Date.parse(query.from ?? ""));
  });

  test("a day that is none is left out", () => {
    expect(queryOf({ from: "yesterday" })).toEqual({});
  });
});
