/** How a time is said: "24 hours", "7 days". */
const time = (value: number, unit: "minutes" | "hours" | "days") =>
  `${value} ${value === 1 ? unit.slice(0, -1) : unit}`;

export const words = {
  title: "Settings",
  /** What the page is to the admin of a customer of an app. */
  signIn: "Sign-in",
  usual: "Everything here is as usual",
  unusual: (n: number) =>
    n === 1 ? "1 setting is not the usual" : `${n} settings are not the usual`,
  marked: "Not the usual",
  time,
  groups: {
    signin: "How people sign in",
    domains: "Your domains",
    lasting: "How long a sign-in lasts",
    agents: "Risky changes by agents",
    mail: "Mail",
    log: "The audit log",
    name: "The name",
  },
  method: {
    passkey: "a passkey",
    password: "a password",
    email_code: "a code by mail",
    outside_login: "another login",
    outside_login_of_app: "the app's login at Google or GitHub",
  } as Record<string, string>,
  signInNow: (ways: string, second: boolean) =>
    second ? `With ${ways}, and a second step` : `With ${ways}, one step`,
  domainsNow: (added: number, proven: number) => {
    if (added === 0) return "None added";
    return proven === 0 ? `${added} added, none proven` : `${added} added, ${proven} proven`;
  },
  domainsUnknown: "Could not be read just now",
  lastingNow: (longest: string, idle: string) =>
    `For ${longest} at most, or until ${idle} without use`,
  mailNow: {
    installation: "Through the mail server of whoever runs Hallkeep",
    own: (host: string) => `Through ${host}`,
    ownUnknown: "Through your own mail server",
    nothing: "No letters can be sent",
  },
  logNow: (days: number) => `Entries are kept ${days} days`,
  agentsNow: (waits: boolean) =>
    waits ? "Wait until a person says yes" : "Are made at once, without asking anybody",
  /** Which file sets a line. */
  setBy: (file: string) => `${file} sets this`,
  byFile: (file: string) =>
    `The configuration file ${file} sets this. Applying it again may undo a change made here.`,
  or: (all: readonly string[]) =>
    all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} or ${all.at(-1)}`,
  does: "What this does to people",
  save: "Save",
  busy: "Saving…",
  cannot: "Only an admin changes this.",
} as const;
