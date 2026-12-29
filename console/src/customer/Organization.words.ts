export const words = {
  title: "Organization",
  name: "Its name",
  rename: "Change the name",
  log: "What was done",
  readLog: "Read the log",
  end: {
    title: "Ending it",
    what: (organization: string) =>
      `Ending ${organization} stops it at once for everybody in it. For 30 days whoever runs Hallkeep can bring it back, and then all of it is removed, its log included. Take the log with you first.`,
    download: "Download the log",
    trigger: (organization: string) => `End ${organization}`,
    ask: (organization: string) => `End ${organization}?`,
    lost: (organization: string, app: string) => [
      `Nobody signs in to ${organization}, or to ${app} through it.`,
      "Every key and every invitation of it stops.",
      "After 30 days nothing of it can be had again.",
    ],
    yes: (organization: string) => `Yes, end ${organization}`,
    busy: "Ending…",
    no: (organization: string) => `Keep ${organization}`,
  },
} as const;
