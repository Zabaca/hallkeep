import { expect, test } from "bun:test";
import { words } from "./FromOther.words.ts";

test("who loses an app is said by name, and the rest is counted", () => {
  const { who, accessOf } = words.giveUp;
  expect(who(["Ana"], 0, false, "Notes")).toBe("Ana can no longer use Notes from here.");
  expect(who(["Ana", "June"], 0, false, "Notes")).toBe(
    "Ana and June can no longer use Notes from here.",
  );
  expect(who(["Ana", "June"], 1, false, "Notes")).toBe(
    "Ana, June and 1 other can no longer use Notes from here.",
  );
  expect(who(["Ana", "June"], 98, true, "Notes")).toBe(
    "Ana, June and 98 others, and more, can no longer use Notes from here.",
  );
  expect(accessOf(["Front desk"], 0, false)).toBe("The access that was given here to Front desk.");
});
