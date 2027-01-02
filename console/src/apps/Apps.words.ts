export const words = {
  title: "Apps",
  count: (n: number) => (n === 1 ? "1 app" : `${n} apps`),
  add: "Add an app",
  empty: {
    title: "No apps yet",
    detail: "Add the first app that your people sign in to. It takes a few minutes.",
  },
  off: "Turned off",
  broken: "Does not work",
  /** Of one's own alone: another organization that it is open to gives it to its own people. */
  nobody: (organization: string) => `Nobody of ${organization} can use it`,
  others: {
    title: "From other organizations",
    /** What it was called when it opened the app. */
    of: (owner: string | null) => (owner === null ? "Of another organization" : `Of ${owner}`),
    command: "hallkeep app from-others",
  },
  command: "hallkeep app list",
  file: "hallkeep export hallkeep.toml",
} as const;
