import { clockTime, dayName, fullDay } from "../lib/time.ts";
import { words as time } from "../lib/time.words.ts";
import { words } from "./shared.words.ts";

/** A day and a time, to stand inside a sentence: "today at 14:06", "on 3 June at 09:00". */
export const moment = (at: string, now: Date = new Date()): string => {
  const when = new Date(at);
  const day = dayName(when, now);
  const clock = clockTime(when);
  if (day === time.today) return words.today(clock);
  if (day === time.yesterday) return words.yesterday(clock);
  return words.on(day, clock);
};

/** The same on paper, which is read on another day: "on 3 June 2027 at 09:00". */
export const momentInFull = (at: string): string => {
  const when = new Date(at);
  return words.on(fullDay(when), clockTime(when));
};

/** A day alone, to stand inside a sentence: "today", "on 3 June". */
export const onDay = (at: string, now: Date = new Date()): string => {
  const day = dayName(new Date(at), now);
  return day === time.today ? words.thisDay : words.onDay(day);
};

/** The same, after "until": "3 June at 09:00". */
export const until = (at: string, say: (at: string) => string = moment): string => {
  const said = say(at);
  return said.startsWith("on ") ? said.slice(3) : said;
};
