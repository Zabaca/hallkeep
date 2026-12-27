import { clockTime, dayName } from "../lib/time.ts";
import { words as time } from "../lib/time.words.ts";
import { words } from "./Top.words.ts";

/** A moment as it stands in a sentence: "today at 10:42", "on 3 June at 09:00". */
export const inASentence = (at: string, now = new Date()): string => {
  const moment = new Date(at);
  const day = dayName(moment, now);
  const clock = clockTime(moment);
  if (day === time.today) return words.today(clock);
  if (day === time.yesterday) return words.yesterday(clock);
  return words.on(day, clock);
};

/** A date in full, with the year only when it is another one: "26 December". */
export const theDate = (at: string, now = new Date()): string => {
  const moment = new Date(at);
  const year = moment.getFullYear() === now.getFullYear() ? {} : { year: "numeric" as const };
  return new Intl.DateTimeFormat(time.locale, { day: "numeric", month: "long", ...year }).format(
    moment,
  );
};
