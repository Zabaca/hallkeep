export const words = {
  title: "Offered by other organizations",
  what: "what other organizations offer",
  offers: (owner: string, app: string) => `${owner} offers you ${app}.`,
  comes: (owner: string, app: string) =>
    `With a yes, ${app} can be used from here, and nobody gets in until you let them in. ${owner} learns what this organization is called.`,
  /** Anybody can call an organization anything, and nobody here has seen this one before. */
  names: "Both names are the other organization's own words. Accept only what you expected.",
  since: "Offered",
  others: "Whoever manages the apps here answers this.",
  accept: { label: (app: string) => `Accept ${app}`, busy: "Accepting…" },
  refuse: {
    trigger: (app: string) => `Refuse ${app}`,
    title: (app: string) => `Refuse ${app}?`,
    offer: (app: string) => `The offer of ${app}.`,
    all: "Every other offer that the same organization made you.",
    /** Two organizations can have one name, and an offer does not say more of whose it is. */
    allOf: (owner: string, apps: readonly string[]) =>
      `Every other offer that the same organization made you. Also offered under the name ${owner}: ${apps.join(", ")}.`,
    day: "For a day it can offer you nothing more.",
    note: "What you want of it, accept first.",
    yes: (app: string) => `Yes, refuse ${app}`,
    busy: "Refusing…",
    no: "Keep the offer",
    done: (owner: string, app: string) =>
      `${app} was refused. ${owner} can offer you nothing more for a day.`,
    gone: (owner: string, app: string) =>
      `The offer of ${app} by ${owner} is not there any more: somebody answered it or took it back meanwhile. You refused nothing.`,
  },
} as const;
