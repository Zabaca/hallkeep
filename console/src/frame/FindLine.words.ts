export const words = {
  label: "Find something, or say what you want done",
  placeholder: "Find or say what you want done",
  looking: "Looking…",
  noneInRest: "Nothing in the others is called that.",
  missed: (titles: string[]) =>
    `Not looked through, because Hallkeep did not answer: ${titles.join(", ")}. Type again to try.`,
  none: "Nothing here is called that. The line finds people, apps and groups by their names, a refused sign-in by its reference, and what you can do.",
} as const;
