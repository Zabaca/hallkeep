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
    stays: (app: string, from: string) =>
      `What ${app} has kept of its own stays there: ask ${from} about that. Its people are not removed either. Each keeps how they sign in, and whatever else they belong to.`,
    download: "Download the log",
    trigger: (organization: string) => `End ${organization}`,
    ask: (organization: string) => `End ${organization}?`,
    lost: (organization: string, app: string) => [
      `Nobody signs in to ${organization}, or to ${app} through it.`,
      `${app} is told to sign everybody of it out. If it does not listen for sign-outs, or uses SAML, it is told nothing: whoever is in it now stays in until it ends that itself.`,
      "Every key and every invitation of it stops.",
      "After 30 days nothing of it can be had again.",
    ],
    yes: (organization: string) => `Yes, end ${organization}`,
    busy: "Ending…",
    no: (organization: string) => `Keep ${organization}`,
  },
} as const;
