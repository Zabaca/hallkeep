import type { components } from "../api/schema.ts";

export type Rules = components["schemas"]["SignInRules"];
export type Method = components["schemas"]["SignInMethod"];

/** What a new organization has, and what is right as it is. */
export const USUAL = {
  methods: ["passkey", "password"] as readonly Method[],
  second_step: true,
  idle_minutes: 24 * 60,
  longest_hours: 7 * 24,
  audit_kept_days: 365,
  agents_need_approval: true,
};

export const sameWays = (a: readonly string[], b: readonly string[]): boolean =>
  a.length === b.length && a.every((one) => b.includes(one));

/** How many of the settings on the page of settings are not the usual. */
export const notUsual = (of: {
  rules: Rules;
  audit_kept_days: number;
  agents_need_approval: boolean;
  through: components["schemas"]["MailThrough"];
}): { signIn: number; lasting: number; mail: number; log: number; agents: number } => ({
  signIn:
    Number(!sameWays(of.rules.methods, USUAL.methods)) +
    Number(of.rules.second_step !== USUAL.second_step),
  lasting:
    Number(of.rules.idle_minutes !== USUAL.idle_minutes) +
    Number(of.rules.longest_hours !== USUAL.longest_hours),
  // A mail server of their own is nothing unusual; none at all is.
  mail: Number(of.through === "nothing"),
  log: Number(of.audit_kept_days !== USUAL.audit_kept_days),
  agents: Number(of.agents_need_approval !== USUAL.agents_need_approval),
});

export type Unit = "minutes" | "hours" | "days";

export const IN_MINUTES: Record<Unit, number> = { minutes: 1, hours: 60, days: 24 * 60 };

/**
 * A time as a whole number of the largest unit that holds it, so that what was set through the
 * API is shown as it is and saved as it was. A day alone is 24 hours.
 */
export const inUnits = (minutes: number): { value: number; unit: Unit } => {
  const day = IN_MINUTES.days;
  if (minutes > day && minutes % day === 0) return { value: minutes / day, unit: "days" };
  if (minutes > 0 && minutes % 60 === 0) return { value: minutes / 60, unit: "hours" };
  return { value: minutes, unit: "minutes" };
};
