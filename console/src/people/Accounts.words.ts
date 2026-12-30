export const words = {
  title: "Accounts at outside logins",
  takenOff: (server: string) => `Taken off, ${server}`,
  loginRemoved: (server: string) => `The login was removed, ${server}`,
  stays: "Kept, so that they are known by it if they come again.",
  since: (date: string) => `Since ${date}`,
  notIt: "It was not theirs",
  notItSaid: (login: string, date: string) => `${login}, since ${date}: It was not theirs`,
  removeTitle: (login: string, name: string, date: string) =>
    `Remove the account at ${login} from ${name}, connected ${date}?`,
  removeTakenOff: (name: string, date: string) =>
    `Remove the account that ${name} took off, connected ${date}?`,
  removeLost: (name: string) => `It signs nobody in as ${name} any more.`,
  signedOut: (name: string) => `Whoever signed in by it as ${name} is signed out of Hallkeep.`,
  apps: (name: string) =>
    `Every sign-in of ${name} to an app ends. An app may keep somebody signed in until they sign out there too.`,
  onlyWay: "It may be their only way in. Then they need a recovery.",
  asNew: (login: string) =>
    `${login} lets everybody in, so whoever has that account can then come in by it as somebody new.`,
  note: "It belongs to nobody then, and whoever it is can connect it. Keys and agents made while it was here go on.",
  log: "See what was done in the audit log",
  keep: "Keep it",
  yes: "Remove the account",
  removing: "Removing…",
  removed: (name: string) => `The account is removed from ${name}`,
} as const;
