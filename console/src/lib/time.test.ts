import { describe, expect, test } from "bun:test";
import { dayName, exactTime, shortTime } from "./time.ts";

const now = new Date("2026-12-23T14:00:00Z");
const at = (iso: string) => new Date(iso);

describe("times in the reader's zone", () => {
  test("says only as much as is needed", () => {
    expect(shortTime(at("2026-12-23T13:20:00Z"), now, "UTC")).toBe("13:20");
    expect(shortTime(at("2026-12-22T16:12:00Z"), now, "UTC")).toBe("Yesterday 16:12");
    expect(shortTime(at("2026-12-21T02:00:00Z"), now, "UTC")).toBe("Monday 02:00");
    expect(shortTime(at("2026-03-04T09:00:00Z"), now, "UTC")).toBe("4 March");
    expect(shortTime(at("2025-03-04T09:00:00Z"), now, "UTC")).toBe("4 March 2025");
  });

  test("today and yesterday follow the zone, not UTC", () => {
    const late = at("2026-12-22T23:30:00Z");
    expect(dayName(late, now, "UTC")).toBe("Yesterday");
    expect(dayName(late, now, "Europe/Berlin")).toBe("Today");
    expect(shortTime(late, now, "Europe/Berlin")).toBe("00:30");
    expect(shortTime(late, now, "America/Los_Angeles")).toBe("Yesterday 15:30");
  });

  test("the exact time names the day, the second and the zone", () => {
    const exact = exactTime(at("2026-12-23T13:20:05Z"), "Europe/Berlin");
    expect(exact).toContain("23 December 2026");
    expect(exact).toContain("14:20:05");
    expect(exact).toContain("CET");
  });
});
