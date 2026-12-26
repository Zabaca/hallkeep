export const words = {
  title: "Apps",
  count: (n: number) => (n === 1 ? "1 app" : `${n} apps`),
  add: "Add an app",
  empty: {
    title: "No apps yet",
    detail: "Add the first app that your people sign in to. It takes a few minutes.",
  },
  off: "Turned off",
  nobody: "Nobody can use it",
  some: (names: string[], more: number) =>
    more === 0 ? names.join(", ") : `${names.join(", ")} and ${more} more`,
  given: (n: number) => `Given to ${n}`,
  command: "hallkeep app list",
  file: "hallkeep export hallkeep.toml",
} as const;
