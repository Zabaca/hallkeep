import { expect, test } from "bun:test";
import { whenUsed } from "./used.ts";

const now = new Date("2026-12-27T12:00:00");

test("a use that was just noted is not said to the minute", () => {
  expect(whenUsed("2026-12-27T11:55:00", now)).toBe("in the last 10 minutes");
});

test("an older one is said as about when it was", () => {
  expect(whenUsed("2026-12-27T09:21:00", now)).toBe("today around 09:21");
  expect(whenUsed("2026-12-26T09:21:00", now)).toBe("yesterday around 09:21");
  expect(whenUsed("2026-11-03T09:21:00", now)).toBe("on 3 November around 09:21");
});
