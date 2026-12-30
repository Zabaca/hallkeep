import { inUnits, type Method, type Rules } from "./usual.ts";
import { words } from "./words.ts";

/** "a passkey or a password" */
export const ways = (methods: readonly Method[]): string =>
  words.or(methods.map((one) => words.method[one] ?? one));

export const lasts = (minutes: number): string => {
  const { value, unit } = inUnits(minutes);
  return words.time(value, unit);
};

export const signInNow = (rules: Rules): string =>
  words.signInNow(ways(rules.methods), rules.second_step);

export const domainsNow = (all: { items: readonly { proven: boolean }[] }): string =>
  words.domainsNow(all.items.length, all.items.filter((one) => one.proven).length);

export const lastingNow = (rules: Rules): string =>
  words.lastingNow(lasts(rules.longest_hours * 60), lasts(rules.idle_minutes));
