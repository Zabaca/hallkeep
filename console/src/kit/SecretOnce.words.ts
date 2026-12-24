export const words = {
  title: (label: string) => `Copy the ${label} now`,
  once: "It is shown only this once. Hallkeep does not keep a copy it could show again.",
  leaving: {
    title: (label: string) => `You have not saved the ${label} yet`,
    detail: "It is shown only this once. If you go on now, nobody can see it again.",
    go: "Go on without it",
    stay: (label: string) => `Back to the ${label}`,
  },
  keep: "I have saved it",
  kept: (label: string) => `The ${label} is set, and will not be shown again.`,
} as const;
