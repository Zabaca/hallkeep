const list = new Intl.ListFormat("en-GB", { type: "conjunction" });

export const words = {
  what: "the plan",
  none: "Applying this would change nothing",
  was: "was",
  becomes: "will be",
  kind: { add: "Add", change: "Change", remove: "Take away" },
  seen: (losses: string[]) =>
    `I have seen that ${list.format(losses.map((l) => l.replace(/\.$/, "")))}.`,
  tickFirst: "Tick the line above first: this takes something from people.",
} as const;
