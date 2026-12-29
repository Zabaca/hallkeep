export const words = {
  apart: (n: number) =>
    n === 1
      ? "This app calls itself the same, and it was said that it is another account:"
      : "These apps call themselves the same, and it was said that they are other accounts:",
  same: (n: number) =>
    n === 1
      ? "This app calls itself the same, so the two count as one:"
      : "These apps call themselves the same, so all count as one:",
  means: "Whoever has a name in one is the same person in the other.",
} as const;
