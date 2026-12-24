import { expect, test } from "bun:test";
import { fill } from "./fill.ts";

test("a sentence is filled, and is none when something it names is missing", () => {
  expect(fill("gave {to} access to {app}", { to: "Robin", app: "Wiki" })).toEqual([
    "gave ",
    "Robin",
    " access to ",
    "Wiki",
    "",
  ]);
  expect(fill("made {organization}", { app: "Wiki" })).toBeUndefined();
  expect(fill("nothing", {})).toEqual(["nothing"]);
});
