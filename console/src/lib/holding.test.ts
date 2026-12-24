import { expect, test } from "bun:test";
import { hold, isHeld, unlessHeld } from "./holding.ts";

test("nothing goes on while the page is held, until it is let go or somebody insists", () => {
  const went: string[] = [];
  let insist = () => {};
  const release = hold((go) => {
    insist = go;
  });
  unlessHeld(() => went.push("first"));
  expect([went, isHeld()]).toEqual([[], true]);
  insist();
  expect(went).toEqual(["first"]);
  release();
  release();
  unlessHeld(() => went.push("second"));
  expect([went, isHeld()]).toEqual([["first", "second"], false]);
});
