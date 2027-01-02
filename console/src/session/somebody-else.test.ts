import { expect, test } from "bun:test";
import { mayBeSomebodyElse } from "./somebody-else.ts";

const at = (id: string, caller_id: string | null) => ({ id, caller_id });

test("the same person is not somebody else, wherever they have joined or left meanwhile", () => {
  expect(mayBeSomebodyElse([at("a", "1")], [at("a", "1")])).toBe(false);
  expect(mayBeSomebodyElse([at("a", "1")], [at("b", "2"), at("a", "1")])).toBe(false);
  expect(mayBeSomebodyElse([at("a", "1"), at("b", "2")], [at("b", "2")])).toBe(false);
});

test("another id in an organization, or none of theirs, is somebody else", () => {
  expect(mayBeSomebodyElse([at("a", "1")], [at("a", "3")])).toBe(true);
  expect(mayBeSomebodyElse([at("a", "1"), at("b", "2")], [at("a", "1"), at("b", "3")])).toBe(true);
  expect(mayBeSomebodyElse([at("a", "1")], [at("b", "3")])).toBe(true);
  expect(mayBeSomebodyElse([at("a", "1")], [])).toBe(true);
});

test("where an organization asks for another sign-in, nothing says that it is still them", () => {
  expect(mayBeSomebodyElse([at("a", "1")], [at("a", null)])).toBe(true);
  expect(mayBeSomebodyElse([at("a", "1"), at("b", "2")], [at("a", null), at("b", "2")])).toBe(
    false,
  );
  // Where they were never named, there is nobody to be another than.
  expect(mayBeSomebodyElse([at("a", null)], [at("a", "1")])).toBe(false);
  expect(mayBeSomebodyElse([], [at("a", "1")])).toBe(false);
});
