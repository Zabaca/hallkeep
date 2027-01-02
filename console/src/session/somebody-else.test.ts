import { expect, test } from "bun:test";
import { isSomebodyElse } from "./somebody-else.ts";

const at = (id: string, caller_id: string | null) => ({
  id,
  caller_id,
  role: caller_id === null ? null : ("admin" as const),
});

test("the same person is not somebody else, wherever they have joined or left meanwhile", () => {
  expect(isSomebodyElse([at("a", "1")], [at("a", "1")])).toBe(false);
  expect(isSomebodyElse([at("a", "1")], [at("b", "2"), at("a", "1")])).toBe(false);
  expect(isSomebodyElse([at("a", "1"), at("b", "2")], [at("b", "2")])).toBe(false);
});

test("another id in an organization, or none of theirs, is somebody else", () => {
  expect(isSomebodyElse([at("a", "1")], [at("a", "3")])).toBe(true);
  expect(isSomebodyElse([at("a", "1"), at("b", "2")], [at("a", "1"), at("b", "3")])).toBe(true);
  expect(isSomebodyElse([at("a", "1")], [at("b", "3")])).toBe(true);
  expect(isSomebodyElse([at("a", "1")], [])).toBe(true);
});

test("an organization that asks for another sign-in does not say who is there", () => {
  expect(isSomebodyElse([at("a", "1")], [at("a", null)])).toBe(false);
  expect(isSomebodyElse([at("a", null)], [at("a", "1")])).toBe(false);
  expect(isSomebodyElse([], [at("a", "1")])).toBe(false);
  // Nor is that of one where they never were a word for them.
  expect(isSomebodyElse([at("a", "1")], [at("c", null)])).toBe(true);
});
