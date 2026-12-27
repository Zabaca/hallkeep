import { describe, expect, test } from "bun:test";
import { andAbout, filtersIn, queryOf, withFilter } from "./filters.ts";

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
      about: ["app.b2", "person.c3"],
      from: "2027-01-10",
      to: "2027-01-10",
    });
    expect(query.actor).toBe("a1");
    expect(query.about).toEqual(["b2", "c3"]);
    const day = 24 * 60 * 60 * 1000;
    expect(Date.parse(query.until ?? "") - Date.parse(query.from ?? "")).toBeLessThanOrEqual(
      day + 60 * 60 * 1000,
    );
    expect(Date.parse(query.until ?? "")).toBeGreaterThan(Date.parse(query.from ?? ""));
  });

  test("two things to be named stand there one by one, and one of a sort takes another's place", () => {
    const two = withFilter("http://h/o/audit-log", "about", ["person.a", "app.b"]);
    expect(filtersIn(new URL(two).search).about).toEqual(["person.a", "app.b"]);
    expect(andAbout(["app.b"], "person.a")).toEqual(["app.b", "person.a"]);
    expect(andAbout(["app.b"], "app.c")).toEqual(["app.c"]);
    expect(andAbout(["person.a", "app.b"], "group.g")).toEqual(["app.b", "group.g"]);
  });

  test("a day that is none is left out", () => {
    expect(queryOf({ from: "yesterday" })).toEqual({});
  });
});
