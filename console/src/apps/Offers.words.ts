/** Somebody else chose it, and writes no sentence of ours with it. As on the page for an agent's yes. */
const quoted = (name: string) => `"${name.replace(/[\\"]/g, "\\$&")}"`;

export const words = {
  title: "Offered by other organizations",
  what: "what other organizations offer",
  offers: (owner: string, app: string) =>
    `The organization ${quoted(owner)} offers you ${quoted(app)}.`,
  comes: (owner: string, app: string) =>
    `With a yes, you can let people in to ${quoted(app)}, and nobody gets in before. Whoever of you opens it is made known to ${quoted(owner)}, by name and address. ${quoted(owner)} also learns the name and the id of this organization.`,
  /** Anybody can call an organization anything, and nobody here has seen this one before. */
  names: "Both names are the other organization's own words. Accept only what you expected.",
  meanwhile: (owner: string, app: string) =>
    `The offer of ${quoted(app)} by ${quoted(owner)} is not there any more: somebody answered it or took it back meanwhile.`,
  since: "Offered",
  others: "Whoever manages the apps here answers this.",
  accept: { label: (app: string) => `Accept ${app}`, busy: "Accepting…" },
  refuse: {
    trigger: (app: string) => `Refuse ${app}`,
    title: (app: string) => `Refuse ${app}?`,
    offer: (app: string) => `The offer of ${quoted(app)}.`,
    all: "Every other offer that the same organization made you.",
    /** Two organizations can have one name, and an offer does not say more of whose it is. */
    allOf: (owner: string, apps: readonly string[]) =>
      `Every other offer that the same organization made you. Also offered under the name ${quoted(owner)}: ${apps.map(quoted).join(", ")}.`,
    day: "For a day it can offer you nothing more.",
    note: "What you want of it, accept first.",
    yes: (app: string) => `Yes, refuse ${app}`,
    busy: "Refusing…",
    no: "Keep the offer",
    done: (owner: string, app: string) =>
      `${quoted(app)} was refused. ${quoted(owner)} can offer you nothing more for a day.`,
    gone: (owner: string, app: string) =>
      `The offer of ${quoted(app)} by ${quoted(owner)} is not there any more: somebody answered it or took it back meanwhile. You refused nothing.`,
    unsure: (owner: string, app: string) =>
      `The offer of ${quoted(app)} by ${quoted(owner)} is not there any more. Hallkeep did not answer when you refused it, so it was refused, or somebody answered it or took it back meanwhile. The log says which.`,
  },
} as const;
