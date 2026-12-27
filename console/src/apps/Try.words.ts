export const words = {
  title: "Try it",
  stopped: (when: string) => `Something in this app's name was stopped${when}`,
  open: (app: string) => `Open ${app} and sign in`,
  again: (app: string) => `Open ${app} again`,
  how: (app: string) =>
    `${app} opens in a new tab. Sign in there with its single sign-on button, then come back here.`,
  howFront: (app: string) =>
    `${app} opens in a new tab. Once your proxy is set up, it lets you in by way of Hallkeep.`,
  waiting: (app: string) => `Waiting for ${app} to send you to Hallkeep`,
  told: (app: string) => `See what ${app} is told about you`,
  other: "Check it for somebody else",
  otherHelp: "Type a part of their name or address. Nothing is sent to them.",
  find: "Who",
  found: "People to check",
  check: "Check",
  checking: "Checking…",
  nobody: "Nobody here is called that.",
  unproven: (app: string) =>
    `That is by your rules. Nobody has signed in to ${app} yet, so whether it is connected right shows at the first try.`,
} as const;
