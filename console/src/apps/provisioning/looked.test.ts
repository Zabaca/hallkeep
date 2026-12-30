import { expect, test } from "bun:test";
import {
  areFew,
  changesShown,
  isAsked,
  kindsIn,
  type Preview,
  takesYes,
  troublesIn,
  yesTo,
} from "./looked.ts";

const none: Preview["counts"] = {
  asks: 0,
  delete: 0,
  delete_at_once: 0,
  make: 0,
  match: 0,
  change: 0,
  turn_off: 0,
  fits: 0,
  address_taken: 0,
  not_told: 0,
  stays: 0,
  of_others: 0,
  of_nobody: 0,
};

test("only what there is of is said, and what waits for somebody first", () => {
  expect(kindsIn(none)).toEqual([]);
  expect(kindsIn({ ...none, fits: 4, of_nobody: 12, make: 3, asks: 6 })).toEqual([
    "asks",
    "make",
    "of_nobody",
    "fits",
  ]);
  expect(areFew({ ...none, make: 4, of_nobody: 6 })).toBe(true);
  expect(areFew({ ...none, make: 5, of_nobody: 6 })).toBe(false);
});

test("the button says what a yes does, and nothing of what it does not cover", () => {
  const many = { ...none, make: 2900, match: 97, turn_off: 3, asks: 6, delete: 2 };
  expect(yesTo(many, "Notion", true)).toBe("Yes: make 2,900, keep 97 and turn off 3");
  expect(yesTo({ ...none, make: 2, match: 1 }, "Notion", true)).toBe(
    "Yes, look after these 3 accounts",
  );
  // Later there is nothing to begin with, so it says what is done, however few they are.
  expect(yesTo({ ...none, make: 1 }, "Notion", false)).toBe("Yes: make 1");
  expect(yesTo({ ...none, asks: 2, delete: 1 }, "Notion", false)).toBeUndefined();
  expect(yesTo({ ...none, asks: 2 }, "Notion", true)).toBe(
    "Yes, look after the accounts in Notion",
  );
});

test("a look that nobody asked for is no question, once there was a yes", () => {
  const last: Preview = {
    id: "1",
    made_at: "2027-01-10T09:30:00Z",
    good_until: "2027-01-10T10:30:00Z",
    asked_for: false,
    counts: none,
    unread: 0,
    left_out: 0,
    agreed_at: null,
    deletions_agreed_at: null,
  };
  expect(isAsked(last, "on")).toBe(false);
  expect(isAsked(last, "setting_up")).toBe(true);
  expect(isAsked({ ...last, asked_for: true }, "on")).toBe(true);
  expect(isAsked({ ...last, agreed_at: "2027-01-10T09:40:00Z" }, "setting_up")).toBe(false);
});

test("a change is left out only where the line says it already", () => {
  const change = (field: string, from: string | null, to: string) => ({ field, from, to });
  const changes = [
    change("external_id", null, "0190"),
    change("name", null, "Kim Vega"),
    change("user_name", null, "kim@example.com"),
    change("family_name", null, "Vega"),
    change("address", "kim@example.org", "kim@example.com"),
  ];
  const step = { account: null, changes, strange: [], why: null, trouble: null };
  const line = { person: { id: "1", name: "Kim Vega" }, address: "kim@example.com", step };
  expect(changesShown(line).map((one) => one.field)).toEqual(["family_name", "address"]);
});

test("what the app refused is counted by its reason, and is nobody's question", () => {
  const step = { account: null, changes: [], strange: [], why: null };
  const one = (answer: "theirs" | "delete" | null, trouble: string | null) => ({
    answer,
    step: { ...step, trouble },
  });
  // A deletion that was refused can still have a yes.
  const all = [one(null, "Full."), one(null, "Away."), one(null, "Away."), one("delete", "Away.")];
  expect(troublesIn([...all, one("theirs", null), one(null, null)])).toEqual([
    ["Away.", 2],
    ["Full.", 1],
  ]);
});

test("a line says that a yes takes something back only where a yes is asked for", () => {
  const all = Object.keys(none) as (keyof typeof none)[];
  expect(all.filter(takesYes)).toEqual(["asks", "delete", "make", "match", "change", "turn_off"]);
});
