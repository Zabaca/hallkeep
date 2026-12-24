import { expect, test } from "bun:test";
import { shortName } from "./short-name.ts";

test("a short name is made of the title, as the API takes it", () => {
  for (const [title, name] of [
    ["Front desk", "front-desk"],
    ["  Réception & Café! ", "reception-cafe"],
    ["4th floor", "4th-floor"],
    ["受付", ""],
    [`${"a".repeat(62)} b`, "a".repeat(62)],
  ] as const) {
    expect(shortName(title)).toBe(name);
  }
});
