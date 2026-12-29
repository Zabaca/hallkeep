import { words } from "./time.words.ts";

/** The calendar day a moment falls on in a time zone, counted from 1970. */
const dayNumber = (at: Date, zone: string | undefined): number => {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: zone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(at);
  const get = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return Date.UTC(get("year"), get("month") - 1, get("day")) / 86_400_000;
};

const format = (at: Date, zone: string | undefined, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(words.locale, { timeZone: zone, ...options }).format(at);

const year = (at: Date, zone: string | undefined) => format(at, zone, { year: "numeric" });

const clock = (at: Date, zone: string | undefined) =>
  format(at, zone, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

/** The day, as a heading over what happened on it. */
export const dayName = (at: Date, now: Date, zone?: string): string => {
  const ago = dayNumber(now, zone) - dayNumber(at, zone);
  if (ago === 0) return words.today;
  if (ago === 1) return words.yesterday;
  if (ago > 1 && ago < 7) return format(at, zone, { weekday: "long" });
  return format(at, zone, {
    day: "numeric",
    month: "long",
    ...(year(at, zone) === year(now, zone) ? {} : { year: "numeric" }),
  });
};

/** As short as is clear: the time today, the day and time this week, else the date. */
export const shortTime = (at: Date, now: Date, zone?: string): string => {
  const ago = dayNumber(now, zone) - dayNumber(at, zone);
  if (ago === 0) return clock(at, zone);
  const day = dayName(at, now, zone);
  return ago > 0 && ago < 7 ? `${day} ${clock(at, zone)}` : day;
};

export const clockTime = (at: Date, zone?: string): string => clock(at, zone);

/** A day that is the same day on whatever day it is read. */
export const fullDay = (at: Date, zone?: string): string =>
  format(at, zone, { day: "numeric", month: "long", year: "numeric" });

/** Nothing left out, the zone named. */
export const exactTime = (at: Date, zone?: string): string =>
  format(at, zone, {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
    timeZoneName: "short",
  });
