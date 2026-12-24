import { expect, test } from "bun:test";
import { isReference, matches } from "./match.ts";

test("a job is found by the beginnings of its words, in any order", () => {
  for (const typed of ["add", "gr", "group ad", "NEW", "Add a group"]) {
    expect(matches(typed, "Add a group: new")).toBe(true);
  }
  for (const typed of ["", " ", "dd", "add person", "roup"]) {
    expect(matches(typed, "Add a group: new")).toBe(false);
  }
});

test("a reference is known by its form", () => {
  for (const typed of ["7KQ2-M4XD", " 7kq2m4xd "]) expect(isReference(typed)).toBe(true);
  for (const typed of ["7KQ2", "7KQ2-M4X", "robin vega", "7KQ2--M4XD"]) {
    expect(isReference(typed)).toBe(false);
  }
});
