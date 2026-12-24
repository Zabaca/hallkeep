const counts = ["One thing waits", "Two things wait", "Three things wait"];

export const words = {
  what: "what waits for you",
  none: "Nothing waits for you",
  /** The title of a page says the state. */
  title: (count: number) =>
    count === 0
      ? "Nothing waits for you"
      : `${counts[count - 1] ?? `${count} things wait`} for your yes`,
  reason: (reason: string) => `Its reason, in its own words: “${reason}”`,
  said: { yes: "You said yes.", no: "You said no." },
} as const;
