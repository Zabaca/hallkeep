export const words = {
  title: "You are no longer signed in",
  detail: (name: string) =>
    `Sign in again as ${name} and you are back here with what you filled in. If somebody else signs in, it is thrown away.`,
  signIn: "Sign in",
  going: "Going to sign in…",
  later: "Look at this page first",
  other: {
    title: (name: string) => `${name} is signed in now`,
    detail: (name: string) =>
      `Somebody signed in as ${name} in this browser, so nothing more is sent from this page.`,
    kept: (name: string) =>
      `What was filled in and not saved is still here. Sign in again as ${name} to go on with it. It is thrown away if you go on to the other pages.`,
    again: (name: string) => `Sign in again as ${name}`,
    go: (name: string) => `Go on as ${name}`,
    someone: "Somebody else",
  },
  notSent: {
    code: "somebody_else",
    title: "Not sent: somebody else is signed in now",
    detail: "They signed in in this browser. Nothing was changed.",
    fix: "Sign in again as who you were, or load the page again.",
  },
  notAsked: {
    code: "not_sent",
    title: "Hallkeep did not answer",
    detail: "It may be away, or your connection is. Nothing was sent.",
    fix: "Check your connection and try again.",
  },
} as const;
