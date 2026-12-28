export const words = {
  nobody: (app: string) => `Nobody has been sent to ${app} yet.`,
  last: (who: string, app: string, when: string) => `${who} was last sent to ${app}, ${when}.`,
  you: (app: string, when: string) => `You were the last who was sent to ${app}, ${when}.`,
  somebody: "Somebody",
  onlyIt: (app: string) => `Only ${app} knows whether it let them in.`,
  stopped: (app: string, when: string) => `The last sign-in to ${app} stopped here, ${when}.`,
  asked: (when: string) => `A request in its name was refused since, ${when}. Why?`,
  why: "why it stopped",
  open: (app: string) => `Open ${app}`,
} as const;
