export const words = {
  notSent: {
    code: "somebody_else",
    title: "Not sent: somebody else is signed in now",
    detail: "They signed in in this browser. Nothing was changed.",
    fix: "Sign in again as who you were. Loading the page again as who is signed in now throws away what was filled in.",
  },
  notSentUnsaid: {
    code: "somebody_else",
    title: "Not sent: another sign-in is asked for",
    detail: "Until then it is not said who is signed in here. Nothing was changed.",
    fix: "Sign in, or load the page again.",
  },
  notAsked: {
    code: "not_sent",
    title: "Hallkeep did not answer",
    detail: "It may be away, or your connection is. Nothing was sent.",
    fix: "Check your connection and try again.",
  },
} as const;
