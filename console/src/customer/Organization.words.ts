import { words as apps } from "../apps/FromOther.words.ts";

/** Said as where an app from another organization is given up: an app that hears nothing keeps who is in it. */
const other = apps.giveUp;

export const words = {
  title: "Organization",
  name: "Its name",
  rename: "Change the name",
  log: "What was done",
  readLog: "Read the log",
  end: {
    title: "Ending it",
    what: (organization: string, from: string) =>
      `Once ${organization} has ended, nobody signs in to it. For 30 days it can still be brought back: ask ${from ? `${from}, who can ask whoever runs Hallkeep` : "whoever runs Hallkeep"}. After those days all that Hallkeep has of it is removed, its log included. Take the log with you first.`,
    stays: (organization: string, app: string, from: string) =>
      `What ${app} keeps of ${organization}, and the accounts there, stay: ask ${from} about that. The people themselves stay too. Each keeps how they sign in, and whatever else they belong to.`,
    download: "Download the log",
    trigger: (organization: string) => `End ${organization}`,
    ask: (organization: string) => `End ${organization}?`,
    lost: (organization: string, app: string) => [
      `Nobody signs in to ${organization}, or to ${app} through it.`,
      other.signedOut(app),
      "Every key and every invitation of it stops.",
      "After 30 days nothing that Hallkeep has of it can be had again.",
    ],
    yes: (organization: string) => `Yes, end ${organization}`,
    busy: "Ending…",
    no: (organization: string) => `Keep ${organization}`,
  },
} as const;
