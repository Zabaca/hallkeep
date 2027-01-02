const people = (n: number, one: string, many: string) =>
  n === 1 ? `1 person ${one}` : `${n} people ${many}`;

export const words = {
  /** Where no login's own name is known. */
  other: "another login",
  title: (login: string) => `Everybody must come through ${login}`,
  stands: (login: string) => `Everybody has to come through ${login}.`,
  start: (login: string, ofApp: boolean) =>
    `Then a passkey, a password${ofApp ? ", a code by mail or the app's login at Google or GitHub" : " or a code by mail"} alone lets nobody in any more: people come in by ${login}.`,
  owners: (login: string) => `Owners who get in without ${login}`,
  away: (login: string) =>
    `When ${login} does not answer, or lets you in no more, only these owners get in, with a passkey. Everybody else waits. While it stands, the last of them who can get in so stays an owner.`,
  ask: "Each of them needs a passkey. Hallkeep does not tell you who has one, so ask them.",
  you: (name: string) => `${name} (you)`,
  does: "What it does",
  /** How to meet what the server says is missing. */
  how: (login: string) =>
    `To sign in by ${login}, sign out, use its button and come back here within 15 minutes. A passkey is set up on your page of ways to sign in.`,
  atOnce: (login: string) =>
    `It counts at once: whoever is signed in some other way has to sign in by ${login}.`,
  agents:
    "Agents and their keys go on, also those that somebody made while signed in some other way. End those that nobody should have under Agents.",
  anew: (login: string, several: boolean) =>
    `${login} never ${several ? "say" : "says"} when somebody signed in there. So an app that asks for a new sign-in opens only to the owners who are named here, and to whoever also shows something of their own, such as a passkey, and then goes by ${login} once more.`,
  /** Whoever is named is counted with everybody else, and gets in without it. */
  never: (n: number, login: string) =>
    people(
      n,
      `has never come in by ${login}, and has to do so next, unless named here.`,
      `have never come in by ${login}. Those not named here have to do so next.`,
    ),
  everybody: (login: string) => `Of those counted, everybody has come in by ${login} before.`,
  make: (login: string) => `Make everybody come through ${login}`,
  making: "Saving…",
  made: (login: string) => `Everybody has to come through ${login} now`,
  save: "Save who gets in without it",
  saved: "Who gets in without it is saved",
  back: "To let other ways count again, tick them under Ways to sign in.",
  owner: "Only an owner does this.",
  meanwhile: "It was changed since you read it. What you ticked is laid over what stands now.",
  notYou: (login: string) => `You are not among them: you come in by ${login} alone.`,
  ownerChanges: (login: string) => `An owner says who gets in without ${login}.`,
  /** For the ways to sign in, where only another login is left ticked. */
  useBelow:
    "To have everybody come through another login alone, an owner does it below, where the owners who get in without it are named.",
} as const;
