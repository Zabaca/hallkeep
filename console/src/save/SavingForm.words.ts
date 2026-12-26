export const words = {
  cancel: "Cancel",
  undo: "Put it back as it was",
  saved: "Saved",
  meanwhile: "Someone changed this while you were at it",
  choose: "Nothing of yours is saved yet. Choose which it should be, then save.",
  theirs: (label: string) => `${label}, as it is now`,
  mine: "What you made of it",
  take: "Use theirs",
  keep: "Keep mine",
  on: "On",
  off: "Off",
  empty: "Nothing",
  made: "It was added",
  lost: {
    title: (label: string) => `It was added, but its ${label} cannot be shown`,
    detail: "The answer that had it did not arrive here, and it is given only once.",
    another: (label: string) => `Make a new ${label}`,
    making: "Making it…",
    without: "Go on without it",
  },
  notShown: (n: number) =>
    n === 1
      ? "One more setting is set that has no place here:"
      : `${n} more settings are set that have no place here:`,
  stays: "Saving leaves that as it is.",
} as const;
