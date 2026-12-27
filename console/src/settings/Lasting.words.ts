export const words = {
  form: "How long a sign-in lasts",
  longest: "Sign in again after at most",
  longestUnit: "Unit of the longest time",
  longestHelp: "However much they use it.",
  idle: "Sign in again after being away for",
  idleUnit: "Unit of the time away",
  idleHelp:
    "A page left open in a tab that asks by itself counts as being there, so only the longest time ends such a sign-in.",
  unit: { minutes: "minute", hours: "hour", days: "day" },
  units: { minutes: "minutes", hours: "hours", days: "days" },
  notANumber: "Type a whole number",
  effect: {
    shorter: (time: string) =>
      `It counts at once: whoever signed in more than ${time} ago has to sign in again.`,
    longer: "People stay signed in longer, also on a computer that is lost or shared.",
    shorterIdle: (time: string) =>
      `Whoever has been away for more than ${time} has to sign in again, also now.`,
    longerIdle: "People can be away for longer before they are asked again.",
  },
} as const;
