export const words = {
  // The log is this organization's own, and the app can be open to others, of which nothing is said here.
  nobody: (app: string, organization: string) =>
    `Nobody of ${organization} has been sent to ${app}, as far as the log goes back.`,
  last: (who: string, app: string, organization: string, when: string) =>
    `${who} was the last of ${organization} who was sent to ${app}, ${when}.`,
  since: (app: string, organization: string, when: string) =>
    `Nobody of ${organization} has been sent to ${app} since its certificate was changed here, ${when}.`,
  somebody: "Somebody",
  onlyIt: (app: string) => `Only ${app} knows whether it let them in.`,
  stopped: (app: string, when: string) => `A sign-in to ${app} stopped here, ${when}.`,
  asked: (when: string) => `A request in its name was refused since, ${when}. Why?`,
  why: "why it stopped",
  open: (app: string) => `Open ${app}`,
  told: (app: string) => `See what ${app} would be told of you`,
} as const;
