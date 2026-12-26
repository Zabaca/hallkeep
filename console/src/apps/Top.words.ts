export const words = {
  added: (app: string) => `${app} is added. Now connect it.`,
  untried: (app: string) => `Nobody has signed in to ${app} yet.`,
  unknown: (app: string) =>
    `Nobody has signed in to ${app} lately, so it is not known whether it works.`,
  works: "It works.",
  justNow: (app: string) => `You signed in to ${app} just now.`,
  last: (who: string, when: string) => `Last sign-in: ${who}, ${when}.`,
  lastAt: (when: string) => `Last sign-in ${when}.`,
  you: "you",
  stopped: (when: string) => `It stopped working ${when}.`,
  /** Of an address, which anybody can send: that the app stopped working is not known. */
  refused: (when: string) => `A sign-in was stopped ${when}.`,
  never: "It has not worked yet.",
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
