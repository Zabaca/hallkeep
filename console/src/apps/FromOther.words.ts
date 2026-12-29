/** "Ana Duarte, June Abara and 3 others" */
const names = (some: readonly string[], others: number): string => {
  const all = others === 0 ? some : [...some, others === 1 ? "1 other" : `${others} others`];
  return all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} and ${all.at(-1)}`;
};

export const words = {
  kind: "App from another organization",
  /** It is called here as it was when the app was opened: what it is called since is not told. */
  from: (owner: string | null, since: string) =>
    `${owner === null ? "Of another organization" : `Of ${owner}`}, open to you since ${since}`,
  whose: (owner: string | null, app: string) =>
    `${owner ?? "The other organization"} runs ${app} and sets it up. Who of yours uses it is decided here.`,
  theOwner: "The other organization",
  gone: {
    code: "app_not_found",
    title: "This app is not open to you any more",
    detail: "It was given up here, or the other organization has closed it or removed it.",
    fix: "Look in the list of apps.",
  },
  off: (owner: string, app: string) => `${owner} has turned ${app} off, so nobody gets in.`,
  offKept: "Who may use it stays as it is here, for when it is turned on again.",
  giveUp: {
    trigger: (app: string) => `Give ${app} up`,
    title: (app: string) => `Give ${app} up?`,
    reading: (app: string) => `Who uses ${app} is still being looked up.`,
    unread: (app: string) =>
      `Who uses ${app} could not be looked up. Whoever does can no longer sign in to it from here.`,
    who: (some: readonly string[], others: number, more: boolean, app: string) =>
      `${names(some, others)}${more ? ", and more," : ""} can no longer use ${app} from here.`,
    access: "All access to it that was given here.",
    /** While nobody gets in, only who was let in can be named. */
    accessOf: (some: readonly string[], others: number, more: boolean) =>
      `The access that was given here to ${names(some, others)}${more ? ", and more" : ""}.`,
    signedOut: (app: string) =>
      `Every sign-in to ${app} from here ends. If it does not listen for sign-outs, or uses SAML, it is told nothing: whoever is in it now stays in until it ends that itself.`,
    back: (owner: string, app: string) =>
      `You cannot take that back by yourself. ${owner} would have to open ${app} to you again.`,
    yes: (app: string) => `Yes, give ${app} up`,
    busy: "Giving up…",
    no: (app: string) => `Keep ${app}`,
  },
} as const;
