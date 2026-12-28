import { describe, expect, test } from "bun:test";
import { type Touches, worse } from "./touches.ts";

const counts = { ready: 40, second_step: 0, another_way: 1, no_way: 3 };

const of = (lower: Partial<Touches["worse"]>): Touches => ({
  people: 44,
  joined_lately: 0,
  address_not_said: 0,
  now: counts,
  // biome-ignore lint/suspicious/noThenProperty: the API's word, beside "now"
  then: counts,
  worse: { second_step: 0, another_way: 0, no_way: 0, ...lower },
});

describe("what gets worse", () => {
  test("the gravest comes first, whatever the totals say", () => {
    expect(worse(of({ second_step: 4, no_way: 2 }))).toEqual([
      ["no_way", 2],
      ["second_step", 4],
    ]);
  });

  test("nobody who stands lower, nothing said", () => {
    expect(worse(of({}))).toEqual([]);
  });
});
