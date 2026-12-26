/** How a time is said: "24 hours", "7 days". */
const time = (value: number, unit: "minutes" | "hours" | "days") =>
  `${value} ${value === 1 ? unit.slice(0, -1) : unit}`;

export const words = {
  title: "Settings",
  usual: "Everything here is as usual",
  unusual: (n: number) =>
    n === 1 ? "1 setting is not the usual" : `${n} settings are not the usual`,
  marked: "Not the usual",
  time,
  groups: {
    signin: "How people sign in",
    lasting: "How long a sign-in lasts",
    mail: "Mail",
    log: "The audit log",
    name: "The name",
  },
  method: {
    passkey: "a passkey",
    password: "a password",
    email_code: "a code by mail",
    outside_login: "another login",
  } as Record<string, string>,
  signInNow: (ways: string, second: boolean) =>
    second ? `With ${ways}, and a second step` : `With ${ways}, one step`,
  lastingNow: (longest: string, idle: string) =>
    `For ${longest} at most, or until ${idle} without use`,
  mailNow: {
    installation: "Through the mail server of whoever runs Hallkeep",
    own: (host: string) => `Through ${host}`,
    ownUnknown: "Through your own mail server",
    nothing: "No letters can be sent",
  },
  logNow: (days: number) => `Entries are kept ${days} days`,
  /** Which file sets a line, once the API says it. */
  setBy: (file: string) => `${file} sets this`,
  file: (files: string, many: boolean) =>
    `${files} ${many ? "set" : "sets"} some of this organization. A change made here may be changed back the next time the file is applied.`,
  or: (all: readonly string[]) =>
    all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} or ${all.at(-1)}`,
  and: (all: readonly string[]) =>
    all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} and ${all.at(-1)}`,
  does: "What this does to people",
  save: "Save",
  busy: "Saving…",
  cannot: "Only an admin changes this.",
} as const;
