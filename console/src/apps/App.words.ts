export const words = {
  kind: "App",
  file: (file: string) =>
    `${file} sets this app. If it says anything of what you change here, change it there as well: the next plan of that file puts that back.`,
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
    /** Of one that uses SAML. */
    staysIn: (app: string) =>
      `Nobody can sign in to ${app} any more. Whoever is in it now stays in until it ends that itself, or somebody ends it there: ${app} is told nothing.`,
    accounts: (app: string) =>
      `The accounts that people have in ${app} stay as they are there. Hallkeep goes on looking after them while it is off.`,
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
      `${n === 1 ? "1 person is" : `${n} people are`} known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new.`,
    saml: "What was set up in it for SAML goes for good: its addresses and its certificates.",
    accounts: (n: number, known: boolean) =>
      `What is known of the accounts that ${n === 1 ? "1 person has" : `${n} people have`} or may have in it goes for good${known ? ", with any yes that was given to one of them" : ""}. Hallkeep closes none of them after that, also not for people who have left.`,
    /** Of one that uses SAML and that nobody has come to so, since whoever set it up can do so again. */
    connection: "Its addresses and its certificates for SAML.",
    /** Of one that uses SAML. */
    staysIn: (app: string) =>
      `Whoever is in ${app} now stays in until it ends that itself, or somebody ends it there.`,
    front: "Its front check: the proxy is refused, and nobody reaches the app through it.",
    /** By now more goes than the dialog said. */
    more: {
      title: "Something else goes for good too",
      detail: "Nothing was removed. The list above says now all that goes.",
      fix: "Read it, and decide again.",
    },
    yes: (app: string) => `Yes, remove ${app}`,
    busy: "Removing…",
    no: (app: string) => `Keep ${app}`,
  },
  who: (n: number, more: boolean, app: string) =>
    `${more ? "More than " : ""}${n === 1 ? "1 person" : `${n} people`} can no longer sign in to ${app}.`,
} as const;
