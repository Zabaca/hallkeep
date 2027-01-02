import { words as time } from "../../lib/time.words.ts";

const count = new Intl.NumberFormat(time.locale);
const list = new Intl.ListFormat(time.locale);
const whose = (name: string) => (name.endsWith("s") ? `${name}'` : `${name}'s`);

/** One question about one person's account in an app, and what a yes says. */
export const words = {
  title: "What waits for somebody's word",
  place: (at: number, of: number) => `${count.format(at)} of ${count.format(of)}`,
  since: (at: string) => `Asked ${at}.`,
  next: "Next question",
  skipped: "Whoever is passed over goes on waiting.",
  empty: "Nobody waits any more.",

  ask: {
    theirs: (name: string, app: string) => `Is this ${whose(name)} account in ${app}?`,
    from_elsewhere: (name: string) =>
      `Another system looks after this account. Is it ${whose(name)}?`,
    of_before: (name: string, _: string, had: string) =>
      `This was ${whose(had)} account. Is it ${whose(name)} now?`,
    hand_over: (name: string, _: string, had: string) =>
      `This is known as ${whose(had)} account. Is it ${whose(name)} now?`,
    of_both: (name: string, _: string, had: string) =>
      `This account fits both ${name} and ${had}. Is it ${whose(name)}?`,
    turn_off: (name: string, app: string) => `Turn off ${whose(name)} account in ${app}?`,
    delete: (name: string, app: string) => `Delete ${whose(name)} account in ${app} for good?`,
    none: (name: string, app: string) => `${whose(name)} account in ${app} has to be put right`,
  },
  yes: {
    theirs: (name: string) => `Yes, it is ${whose(name)}`,
    from_elsewhere: (name: string) => `Yes, it is ${whose(name)}, look after it from here`,
    of_before: (name: string) => `Yes, it is ${whose(name)} now`,
    hand_over: (_: string, had: string) => `Yes, take it from ${had}`,
    of_both: (name: string) => `Yes, it is ${whose(name)}`,
    turn_off: () => "Yes, turn it off",
    delete: () => "Yes, delete it for good",
  },
  saying: "Saying yes…",
  said: (name: string) => `The yes about ${whose(name)} account is kept. It is being done.`,
  saidAll: (n: number) => `The yes to these ${count.format(n)} accounts is kept. It is being done.`,
  notTheirsToo: {
    trigger: "It is not theirs",
    ask: (name: string) => `Is this not ${whose(name)} account?`,
    stays: (name: string, app: string) =>
      `The account stays in ${app} as it is, also when ${name} leaves.`,
    staysOf: (name: string, app: string) =>
      `The account stays in ${app} as it is, though ${name} has lost ${app}.`,
    again: (name: string) =>
      `You are asked again only when something else in it points to ${name}.`,
    noOther: (name: string) =>
      `No other account is made for ${name} as long as this one has their address.`,
    nothing: (app: string) => `Nothing is done in ${app}.`,
    yes: (name: string) => `Yes, it is not ${whose(name)}`,
    no: "Go on asking",
    busy: "Saying so…",
    said: (name: string) => `It is kept that this is not ${whose(name)} account.`,
    gone: "So your question about it was closed, and nothing was said of the account.",
    unsure: (name: string) =>
      `Hallkeep did not answer when you said that it is not ${whose(name)} account, so that may be kept or not. "What happened lately", on this page, says whether it is.`,
  },
  saidNotTheirs: (name: string) => `Somebody had said that this is not ${whose(name)} account.`,
  takesBack: "A yes takes that back.",
  forGood: "Whatever is in it goes with it, and nothing brings it back.",
  lost: (name: string, app: string, at: string, group: string | null) =>
    `${name} lost ${app} ${at}${group === null ? "" : `, with the group ${group}`}.`,
  by: (name: string) => `${name} did that.`,
  entry: "See it in the log",
  openPerson: (name: string) => `Open ${name}`,
  lookAgain: "Look again",
  asking: "Asking for it…",
  further: "Look for a question further on",
  meanwhile:
    "This is not what is asked any more: somebody has answered it, or the account has changed.",
  goOn: "Go on with what is asked now",

  here: "Here",
  there: (app: string) => `In ${app}`,
  noAddress: "No address",
  noAccount: "Nothing is known of an account.",
  labels: {
    name: "Name",
    user: "User name",
    addresses: "Addresses",
    id: "Its id there",
    other: "Id from another system",
  },
  closed: "It is turned off.",
  notTheirs: (name: string) => `not known as ${whose(name)}`,
  /** Where the API does not say what is known as theirs: it can be one of theirs from before. */
  notHere: (name: string) => `not ${whose(name)} address here`,
  ofOthers: (names: string[]) => `it is ${list.format(names.map(whose))}`,
  invited: "somebody is invited by it",
  after: "What a yes changes in it",
  others: (names: string[]) => `It has to do with ${list.format(names)} too.`,

  who: {
    owner: "Only an owner can say this.",
    other: "Your role does not reach everybody whom this names, so you cannot say it.",
  },
  owners: "Owners:",

  alike: (n: number) =>
    n === 1 ? "1 more is like this one" : `${count.format(n)} more are like this one`,
  alikeHelp: "Tick only those that you have looked at.",
  row: (app: string, says: string) => `In ${app}: ${says}`,
  saidNotTheirsToo: (what: string) => `${what}. Somebody had said that this account is not theirs`,
  all: "Tick all",
  noneOfThem: "Tick none",
  tickOne: "Tick at least one",
  yesToAll: {
    theirs: (n: number) =>
      n === 1 ? "Yes, this account is theirs" : `Yes, these ${count.format(n)} accounts are theirs`,
    from_elsewhere: (n: number) =>
      n === 1
        ? "Yes, look after this account from here"
        : `Yes, look after these ${count.format(n)} accounts from here`,
  },
  yesToNone: "Yes to those that are ticked",

  deletions: {
    title: (n: number) =>
      n === 1 ? "1 account can be deleted" : `${count.format(n)} accounts can be deleted`,
    trigger: (n: number) =>
      n === 1 ? "Delete 1 account for good" : `Delete ${count.format(n)} accounts for good`,
    ask: (n: number, app: string) =>
      n === 1
        ? `Delete 1 account in ${app} for good?`
        : `Delete ${count.format(n)} accounts in ${app} for good?`,
    whose: (name: string, address: string | null) =>
      address === null ? name : `${name}, ${address}`,
    nobody: "An account without a name",
    more: (n: number) =>
      n === 1
        ? "1 more, who stands in the list behind this"
        : `${count.format(n)} more, who stand in the list behind this`,
    deniedMore: (n: number) =>
      n === 1
        ? "Of 1 of those that are not named here, somebody had said that the account is not theirs"
        : `Of ${count.format(n)} of those that are not named here, somebody had said that the account is not theirs`,
    lost: (n: number) =>
      n === 1
        ? "Whatever is in it goes with it, and nothing brings it back."
        : "Whatever is in them goes with them, and nothing brings it back.",
    unread: "Whose they are could not be read. Close this and try it again.",
    gone: "What would be deleted has changed, so the question about it was closed. Nothing was deleted by it.",
    unsure:
      'What would be deleted has changed, so the question about it was closed. Hallkeep did not answer when you said yes, so that may have been taken or not. "What happened lately", on this page, says what was done.',
    yes: "Yes, delete for good",
    no: "Delete nothing",
    said: (n: number, at: string) =>
      `Somebody said yes ${at} to deleting ${n === 1 ? "1 account" : `${count.format(n)} accounts`} for good.`,
    old: "It is not what would be deleted any more. Read the accounts again to see.",
  },

  workspace: {
    trigger: "Nobody else uses it",
    ask: (own: string) => `Does ${own} have this workspace to itself?`,
    look: (app: string) => `Look in ${app} first who uses it.`,
    waiting: (n: number, deletes: boolean) => {
      const does = deletes ? "deleted for good" : "turned off";
      return n === 1
        ? `Up to 1 account that waits until now is ${does}.`
        : `Up to ${count.format(n)} accounts that wait until now are ${does}.`;
    },
    from: (app: string, own: string, deletes: boolean) =>
      `From then on, the account of whoever loses ${app} here is ${deletes ? "deleted for good" : "turned off"} without asking, also if somebody outside ${own} uses it.`,
    /** To whoever is no owner. */
    ownersWait: (n: number) =>
      n === 1
        ? "1 account of an owner waits, and waits on after this."
        : `${count.format(n)} accounts of owners wait, and wait on after this.`,
    ownersStay: "The accounts of owners are still asked about. For those, an owner has to say it.",
    yes: (own: string) => `Yes, only ${own} uses it`,
    no: "Go on asking",
    busy: "Saying so…",
    said: (own: string, app: string, deletes: boolean) =>
      `Somebody has said that nobody outside ${own} uses this workspace of ${app}. So the account of whoever loses ${app} here is ${deletes ? "deleted for good" : "turned off"} without asking.`,
    /** Until an owner says it too. */
    notForOwners: (n: number) => {
      const wait = n === 0 ? "" : n === 1 ? " 1 waits now." : ` ${count.format(n)} wait now.`;
      return `It was not an owner who said so, so the accounts of owners are still asked about.${wait}`;
    },
    ownersToo: "Say it as an owner",
    fromOwners: (app: string, own: string, deletes: boolean) =>
      `From then on, the account of an owner who loses ${app} here is ${deletes ? "deleted for good" : "turned off"} without asking too, also if somebody outside ${own} uses it.`,
    back: "Ask about each again",
    takingBack: "Taking it back…",
  },
} as const;
