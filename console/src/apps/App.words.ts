export const words = {
  kind: "App",
  file: (file: string) =>
    `${file} sets this app. What is changed here is put back by its next plan, unless the file is changed too.`,
  connection: (date: string) => `Connection: added on ${date}`,
  lately: "What happened lately",
  /** A request of the app that was wrong, in the log on its page. */
  wrong: (self: boolean, who: string | null) => {
    const what = "and the app asked for something that is not set up";
    if (self) return `You tried to sign in, ${what}`;
    return who === null ? `Somebody tried to sign in, ${what}` : `${who} tried to sign in, ${what}`;
  },
  why: "Why?",
  nothing: "Nothing has happened to it yet",
  off: {
    trigger: (app: string) => `Turn ${app} off`,
    title: (app: string) => `Turn ${app} off?`,
    ends: (app: string) => `Every sign-in to ${app} ends.`,
    kept: "Nothing else is lost: you can turn it on again at any time.",
    yes: (app: string) => `Yes, turn ${app} off`,
    busy: "Turning off…",
    no: (app: string) => `Keep ${app} on`,
  },
  remove: {
    trigger: (app: string) => `Remove ${app}`,
    title: (app: string) => `Remove ${app}?`,
    access: "All access to it that was given.",
    secrets: "Its client ID and secret. Added again, it gets new ones, which go into it anew.",
    ids: (n: number) =>
      `${n === 1 ? "1 person is" : `${n} people are`} known there by an id of their own, which nobody can make again.`,
    saml: "What was set up in it for SAML goes for good: its addresses and its certificates.",
    accounts: (n: number, known: boolean) =>
      `What is known of the accounts that ${n === 1 ? "1 person has" : `${n} people have`} or may have in it goes for good${known ? ", with any yes that was given to one of them" : ""}. Hallkeep closes none of them after that, also not for people who have left.`,
    front: "Its front check: the proxy is refused, and nobody reaches the app through it.",
    yes: (app: string) => `Yes, remove ${app}`,
    busy: "Removing…",
    no: (app: string) => `Keep ${app}`,
  },
  who: (n: number, more: boolean, app: string) =>
    `${more ? "More than " : ""}${n === 1 ? "1 person" : `${n} people`} can no longer sign in to ${app}.`,
} as const;
