export const words = {
  added: (app: string) => `${app} is added. Now connect it.`,
  kept: (app: string) => `${app} is added.`,
  untried: (app: string) => `Nobody has signed in to ${app} yet.`,
  either: (app: string) =>
    `Have you set it up in ${app}? Then sign in once under “Try it”, below: this page then says how it went. If not, set it up first, with what is below.`,
  knowsNobody: (app: string) =>
    `${app} knows nobody yet of those who came from another login server.`,
  idsFirst: (app: string) =>
    `Was ${app} there too? Then let nobody open it from here, not even to try it, before whoever runs the move has kept the ids by which it knows people, and says that it can be switched. If it never was there, set it up with what is below, and sign in once under “Try it”.`,
  eitherFront: (app: string) =>
    `Is your proxy set up? Then sign in to ${app} under “Try it”, below: this page then says how it went. If not, set up the proxy first, with what is below.`,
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
  nowhere: (app: string) => `Nobody can sign in to ${app} yet: it is not connected.`,
  findOut: (app: string) =>
    `First find out whether ${app} has a setting for single sign-on. Look in its settings, often under Authentication or Security, for Single sign-on, SSO, OAuth or OpenID Connect. Or search its documentation for “OpenID”.`,
  askThem: "Or ask whoever runs it. You can send them this:",
  question: (app: string, address: string | null) =>
    `Does ${app}${address === null ? "" : ` (${address})`} have a setting for single sign-on with OpenID Connect? If it does, where is it? If it does not, can the web server or proxy in front of it ask another server who may come in?`,
  theQuestion: "the question",
  has: "It has that setting",
  hasNone: "It has none",
  connecting: "Connecting…",
  noAddress: "Then add an address under Advanced, at the end of this page.",
  why: "Why it stopped",
  today: (at: string) => `today at ${at}`,
  on: (day: string, at: string) => `on ${day} at ${at}`,
  yesterday: (at: string) => `yesterday at ${at}`,
} as const;
