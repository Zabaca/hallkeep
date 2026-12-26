import { describe, expect, test } from "bun:test";
import { type Touches, worse } from "./touches.ts";

const counts = { ready: 40, second_step: 0, another_way: 1, no_way: 3 };
const none = { people: 17, again: 0, too_long: 0, away_too_long: 0, proved_too_little: 0 };

const of = (then: Partial<Touches["now"]>, again = 0): Touches => ({
  people: 44,
  now: counts,
  // biome-ignore lint/suspicious/noThenProperty: the API's word, beside "now"
  then: { ...counts, ...then },
  signed_in: { ...none, again },
});

describe("what gets worse", () => {
  test("the gravest comes first, each with how many more it is", () => {
    const touches = of({ second_step: 4, another_way: 2, no_way: 5 }, 6);
    expect(worse(touches)).toEqual([
      ["no_way", 2],
      ["another_way", 1],
      ["second_step", 4],
      ["again", 6],
    ]);
  });

  test("what stays the same, and what gets better, is not said", () => {
    expect(worse(of({ no_way: 0, another_way: 1 }))).toEqual([]);
  });
});
