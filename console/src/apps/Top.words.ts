export const words = {
  added: (app: string) => `${app} is added. Now connect it.`,
  untried: (app: string) => `Nobody has signed in to ${app} yet.`,
  lately: "Nobody has signed in lately.",
  changed: (organization: string, date: string) =>
    `Nobody of ${organization} has signed in since it was changed on ${date}.`,
  doubtful: (times: number, since: string) =>
    `It is not known whether it still works: the last ${times} sign-ins were begun and not finished, since ${since}.`,
  asks: "Why?",
  works: "It works.",
  justNow: (app: string) => `You signed in to ${app} just now.`,
  last: (who: string, when: string) => `Last sign-in: ${who}, ${when}.`,
  lastAt: (when: string) => `Last sign-in ${when}.`,
  you: "you",
  stopped: (when?: string) =>
    when === undefined ? "It stopped working." : `It stopped working ${when}.`,
  unfinished: (app: string) =>
    `${app} did not finish the last sign-in: it was sent somebody and never came for them.`,
  mended: (app: string) => `Done. Now open ${app} again.`,
  sentBack: "People are now sent back to",
  retry: (app: string) => `Open ${app} and sign in once more.`,
  open: (app: string) => `Open ${app}`,
  openAgain: (app: string) => `Open ${app} again`,
  waiting: (app: string) => `Waiting for ${app} to send you to Hallkeep`,
  off: (app: string) => `${app} is turned off. Nobody can sign in to it.`,
  turnOn: (app: string) => `Turn ${app} on`,
  turning: "Turning on…",
  nowhere: (app: string) =>
    `Nobody can sign in to ${app}: it has no front check and no address to come back to. Add one under Advanced.`,
  why: "Why it stopped",
  today: (at: string) => `today at ${at}`,
  on: (day: string, at: string) => `on ${day} at ${at}`,
  yesterday: (at: string) => `yesterday at ${at}`,
} as const;
