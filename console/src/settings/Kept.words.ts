export const words = {
  form: "How long the log is kept",
  days: "Days that an entry is kept",
  daysHelp: "From 30 to 3660. A year is usual.",
  notANumber: "Type a number of days",
  owner: "Only an owner can keep the log for less time, since that removes entries for good.",
  remove: (days: number) => `Remove what is older than ${days} days, for good`,
  tickFirst: "Tick the box first: what is removed does not come back.",
  effect: {
    less: (days: number) =>
      `Entries older than ${days} days are removed within the hour, and do not come back.`,
    more: (days: number) =>
      `Entries are kept ${days} days from now on. What is gone already stays gone.`,
  },
  read: "Read the log",
} as const;
