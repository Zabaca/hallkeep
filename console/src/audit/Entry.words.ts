export const words = {
  kind: "Entry",
  title: "What happened",
  gone: "This entry is not in the log any more.",
  when: "When",
  who: "Who",
  from: "Came from",
  whoKind: {
    person: "a person",
    agent: "an agent",
    operator: "Whoever runs Hallkeep",
    system: "Hallkeep itself",
  },
  key: "With which key",
  keyOf: (agent: string, maker: string | undefined) =>
    maker === undefined ? `A key of ${agent}` : `A key of ${agent}, made by ${maker}`,
  keyUnknown: "A key that is not in the list any more",
  plan: "As part of",
  planOf: (file: string | undefined) =>
    file === undefined ? "a plan of a configuration file" : `a plan of the file ${file}`,
  approval: "A person said yes to it first.",
  reference: "Reference",
  changes: "What was before and after",
  nothing: "nothing",
  hours: (n: number) =>
    n % 24 === 0 && n > 24 ? `${n / 24} days` : n === 1 ? "1 hour" : `${n} hours`,
  minutes: (n: number) =>
    n % 60 === 0 && n >= 60
      ? n === 60
        ? "1 hour"
        : `${n / 60} hours`
      : n === 1
        ? "1 minute"
        : `${n} minutes`,
  why: "Why?",
  more: "More of it",
  labels: {
    address: "Address",
    role: "Role",
    host: "Host",
    why: "What was wrong",
    reason: "Why",
    sent: "What the app sent",
    what: "What was tried",
    count: "How many",
    file: "File",
    asked_at: "Where the app came",
  } as Record<string, string>,
} as const;
