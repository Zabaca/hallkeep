import { expect, test } from "bun:test";
import type { Waiting } from "./looked.ts";
import {
  alikeTo,
  askedOf,
  byName,
  hasTheirAddress,
  isAboveTheirRole,
  isNotTold,
  placeOf,
  questionOf,
  rowOf,
  strangeIn,
  yesOf,
} from "./questions.ts";

const who = (name: string) => ({ id: name.toLowerCase(), name });
const why = (code: string) => ({ code, detail: "", fix: "" });
const one = (name: string, more: Partial<Waiting> = {}): Waiting => ({
  person: who(name),
  address: `${name.toLowerCase()}@example.com`,
  since: "2027-01-10T09:30:00Z",
  answer: "theirs",
  alone: false,
  may_answer: true,
  may_say_not_theirs: true,
  needs_role: "admin",
  had_by: null,
  others: [],
  lost: null,
  read: `${name} 1`,
  step: { account: null, changes: [], strange: [], why: why("strange_address"), trouble: null },
  ...more,
});

test("each question says what a yes to it does", () => {
  const says = (more: Partial<Waiting>) => {
    const asked = one("Kim", more);
    return [questionOf(asked, "Notion"), yesOf(asked)];
  };
  expect(says({})).toEqual(["Is this Kim's account in Notion?", "Yes, it is Kim's"]);
  expect(says({ answer: "take_over" })).toEqual([
    "Another system looks after this account. Is it Kim's?",
    "Yes, it is Kim's, look after it from here",
  ]);
  expect(says({ answer: "take_over", had_by: who("Robin") })).toEqual([
    "This was Robin's account. Is it Kim's now?",
    "Yes, it is Kim's now",
  ]);
  const step = (code: string) => ({ ...one("Kim").step, why: why(code) }) as Waiting["step"];
  expect(says({ answer: "hand_over", had_by: who("Robin"), step: step("somebody_elses") })).toEqual(
    ["This is known as Robin's account. Is it Kim's now?", "Yes, take it from Robin"],
  );
  expect(says({ answer: "hand_over", had_by: who("Robin"), step: step("several_people") })).toEqual(
    ["This account fits both Kim and Robin. Is it Kim's?", "Yes, it is Kim's"],
  );
  expect(says({ answer: "turn_off" })[1]).toBe("Yes, turn it off");
  expect(says({ answer: "delete" })[0]).toBe("Delete Kim's account in Notion for good?");
  expect(says({ answer: null })).toEqual([
    "Kim's account in Notion has to be put right",
    undefined,
  ]);
});

test("a list to tick holds only what is alike, and never what closes or deletes", () => {
  const kim = one("Kim");
  const all = [
    kim,
    one("Ana"),
    one("Tom", { alone: true }),
    one("Sam", { may_answer: false }),
    one("Lee", { answer: "take_over" }),
    one("Mia", { step: { ...one("Mia").step, why: why("by_address") } as Waiting["step"] }),
  ];
  expect(alikeTo(kim, all).map((other) => other.person.name)).toEqual(["Ana"]);
  expect(alikeTo(one("Kim", { alone: true }), all)).toEqual([]);
  for (const answer of ["turn_off", "delete", "hand_over", null] as const) {
    const both = [one("Kim", { answer }), one("Ana", { answer })];
    expect(alikeTo(one("Kim", { answer }), both)).toEqual([]);
  }
  const many = Array.from({ length: 130 }, (_, at) => one(`P${at}`));
  expect(alikeTo(kim, many)).toHaveLength(100);
});

test("another question about the same person is another one", () => {
  expect(placeOf(one("Kim"), [one("Ana"), one("Kim")])).toBe(1);
  expect(placeOf(one("Kim"), [one("Kim", { read: "Kim 2" })])).toBe(-1);
});

test("a row names each address that is not known as theirs, and whose it is", () => {
  const account = {
    ...{ id: "7", external_id: null, name: "K. Vega", user_name: "kim" },
    ...{ addresses: ["kim@example.com", "desk@example.com"], open: true },
  };
  const strange = [{ address: "desk@example.com", of: [who("Robin")], invited: false }];
  const step = { account, strange, changes: [], why: null, trouble: null };
  expect(rowOf(one("Kim", { step }), "Notion")).toBe(
    "In Notion: K. Vega, kim@example.com, desk@example.com (not known as Kim's, it is Robin's)",
  );
  expect(askedOf({ answer: "hand_over", had_by: null, step: null })).toBe("theirs");
});

test("a refusal names people, and not their ids", () => {
  const problem = { code: "account_stays", title: "", detail: "It stays for: kim, ana." };
  expect(byName(problem, [one("Kim"), one("Ana")]).detail).toBe("It stays for: Kim, Ana.");
});

test("their address is looked for in all that the account is known by", () => {
  const mia = one("Mia");
  const account = {
    id: "1",
    external_id: null,
    name: "M",
    user_name: "m",
    addresses: [],
    open: true,
  };
  const has = (address: string | null, more: object) =>
    hasTheirAddress({
      ...mia,
      address,
      step: { ...mia.step, account: { ...account, ...more } } as Waiting["step"],
    });
  expect(has("mia@example.com", {})).toBe(false);
  expect(has("mia@example.com", { addresses: ["Mia@Example.com"] })).toBe(true);
  expect(has("mia@example.com", { user_name: "mia@example.com" })).toBe(true);
  expect(has(null, { user_name: "" })).toBe(false);
});

test("a higher role is named only where it could answer", () => {
  const mia = one("Mia");
  const none = { answer: null, may_answer: false, may_say_not_theirs: false } as const;
  const account = {
    id: "1",
    external_id: null,
    name: "M",
    user_name: "m",
    addresses: [],
    open: true,
  };
  const names = { ...mia.step, account } as Waiting["step"];
  const of = { ...mia.step, account: null } as Waiting["step"];
  expect(isAboveTheirRole({ ...mia, ...none, step: names })).toBe(true);
  expect(isAboveTheirRole({ ...mia, ...none, step: of })).toBe(false);
  expect(isAboveTheirRole({ ...mia, ...none, step: names, may_say_not_theirs: true })).toBe(false);
  expect(isAboveTheirRole({ ...mia, ...none, answer: "theirs", step: names })).toBe(true);
});

test("in an account that changes hands an address is not said to be unknown, only that it is another one", () => {
  const kim = one("Kim", { answer: "hand_over", had_by: who("Robin") });
  const robin = { name: "Robin", address: "robin@example.com" };
  expect(strangeIn(kim, "Kim@example.com", robin)).toBeUndefined();
  expect(strangeIn(kim, "robin@example.com", robin)).toBe("not Kim's address here, it is Robin's");
  expect(strangeIn(kim, "desk@example.org", robin)).toBe("not Kim's address here");
  // Of any other the API says itself what is not theirs, and an address of before is theirs.
  expect(strangeIn(one("Kim"), "kim.before@example.com")).toBeUndefined();
});

test("whoever has not shown their address is no question, and no account of theirs is drawn", () => {
  const step = { ...one("Kim").step, why: why("not_told") } as Waiting["step"];
  const kim = one("Kim", { answer: null, step });
  expect([questionOf(kim, "Notion"), yesOf(kim)]).toEqual([
    "Notion is not told of Kim yet",
    undefined,
  ]);
  expect(isNotTold(kim)).toBe(true);
  expect(isNotTold(one("Kim"))).toBe(false);
});
