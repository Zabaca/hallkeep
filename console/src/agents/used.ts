import { clockTime, dayName } from "../lib/time.ts";
import { words as time } from "../lib/time.words.ts";
import { words } from "./used.words.ts";

/** A key's use is noted at most every five minutes, so the last one may be later than what is kept. */
const NOTED_WITHIN = 10 * 60_000;

/** When a key was last used, said no more exactly than it is known. */
export const whenUsed = (at: string, now = new Date()): string => {
  const moment = new Date(at);
  if (now.getTime() - moment.getTime() < NOTED_WITHIN) return words.lately;
  const day = dayName(moment, now);
  const clock = clockTime(moment);
  if (day === time.today) return words.today(clock);
  if (day === time.yesterday) return words.yesterday(clock);
  return words.on(day, clock);
};
