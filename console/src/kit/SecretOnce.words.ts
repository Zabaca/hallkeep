export const words = {
  title: (label: string) => `Copy the ${label} now`,
  once: "It is shown only this once. Hallkeep does not keep a copy it could show again.",
  keep: "I have saved it",
  kept: (label: string) => `The ${label} is set, and will not be shown again.`,
} as const;
