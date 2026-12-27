export const words = {
  count: (n: number) => (n === 1 ? "1 agent" : `${n} agents`),
  found: (n: number) => (n === 1 ? "1 agent found" : `${n} agents found`),
  find: "Find an agent",
  what: "An agent is a program that runs part of the organization for you, such as a script or an AI model. It gets in with a key, a long secret of its own.",
  empty: {
    title: "No agent yet",
    detail: "Add one, give it its key, and what it does stands in the audit log.",
  },
  nobody: {
    title: "No agent of that name",
    detail: "Look for part of the name, or show the ones that have ended.",
  },
  withEnded: "Show the ones that have ended",
  more: "Show more",
  getting: "Getting them…",
  ended: "Ended",
  endedOn: (date: string) => `ended on ${date}`,
  used: (when: string) => `used ${when}`,
  never: "never used",
  keyEnds: (date: string) => `key ends on ${date}`,
  keyOver: "Its key has run out",
} as const;
