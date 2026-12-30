import { describe, expect, test } from "bun:test";
import { inUnits, notUsual, type Rules, USUAL } from "./usual.ts";

const rules = (more: Partial<Rules> = {}): Rules => ({
  methods: [...USUAL.methods],
  owners_with_passkey: [],
  second_step: true,
  idle_minutes: USUAL.idle_minutes,
  longest_hours: USUAL.longest_hours,
  version: 1,
  notes: [],
  set_by_file: null,
  ...more,
});

describe("what is as usual", () => {
  test("a new organization has nothing that is not", () => {
    const of = { rules: rules(), audit_kept_days: 365, through: "installation" as const };
    expect(notUsual({ ...of, agents_need_approval: true })).toEqual({
      signIn: 0,
      lasting: 0,
      mail: 0,
      log: 0,
      agents: 0,
    });
  });

  test("a mail server of their own is as usual", () => {
    const of = { rules: rules(), audit_kept_days: 365, through: "own" as const };
    expect(notUsual({ ...of, agents_need_approval: true }).mail).toBe(0);
  });

  test("the order of the ways says nothing", () => {
    const of = {
      rules: rules({ methods: ["password", "passkey"] }),
      audit_kept_days: 365,
      through: "installation" as const,
    };
    expect(notUsual({ ...of, agents_need_approval: true }).signIn).toBe(0);
  });

  test("each setting that differs counts", () => {
    const of = {
      rules: rules({ methods: ["passkey"], second_step: false, longest_hours: 24 }),
      audit_kept_days: 30,
      agents_need_approval: false,
      through: "nothing" as const,
    };
    expect(notUsual(of)).toEqual({ signIn: 2, lasting: 1, mail: 1, log: 1, agents: 1 });
  });
});

describe("a time in the largest unit that holds it", () => {
  test.each([
    [1, 1, "minutes"],
    [90, 90, "minutes"],
    [60, 1, "hours"],
    [1440, 24, "hours"],
    [2880, 2, "days"],
    [10_080, 7, "days"],
    [1500, 25, "hours"],
    [0, 0, "minutes"],
  ])("%d minutes is %d %s", (minutes, value, unit) => {
    expect(inUnits(minutes)).toEqual({ value, unit: unit as "days" });
  });
});
