import { words as time } from "../../lib/time.words.ts";

const count = new Intl.NumberFormat(time.locale);
const list = new Intl.ListFormat(time.locale);

/** "1 account", "2,900 accounts". */
const many = (n: number, one: string, more: string) => `${count.format(n)} ${n === 1 ? one : more}`;
const verb = (n: number, one: string, more: string) => (n === 1 ? one : more);

/** The accounts that people have in an app. "Account" never stands alone: it is one in the app. */
export const words = {
  title: (app: string) => `Accounts in ${app}`,
  before: (app: string) =>
    `Hallkeep can make an account in ${app} for whoever may open it here, and close it when they may not. Nothing happens in ${app} before you have seen it and said yes.`,
  setUp: "Set it up",
  form: (app: string) => `How Hallkeep reaches the accounts in ${app}`,
  help: (app: string) =>
    `${app} calls this SCIM, or user provisioning. Its settings give you both of these.`,
  labels: { address: "Address", token_typed: "Token" },
  addressHelp: "It begins with https://, and often ends in scim or v2.",
  tokenHelp: "It is tried at once, and never shown again.",
  tokenKept: "The one that is kept is never shown. Type one only where it changes.",
  tokenAgain: "Type the token again: it is not kept in the browser",
  tokenMoved: "The address was changed meanwhile. Look at it, then type the token again",
  addressMissing: "Type the address that the app names",
  tokenMissing: "Type the token that the app made",
  submit: "Try it and keep it",
  busy: (app: string) => `Asking ${app}…`,

  nothingRead: (app: string) => `Nobody has read yet which accounts there are in ${app}.`,
  read: (app: string) => `Read the accounts in ${app}`,
  again: "Read them again",
  differs: "See what differs now",
  asking: "Asking for them…",
  reading: (app: string, since: string) =>
    `Reading the accounts in ${app}, since ${since}. You can leave this page.`,
  trouble: (app: string) =>
    `${app} did not give its list the last time. It is tried again, and nothing was changed.`,

  now: (app: string, known: number) =>
    `Hallkeep looks after the accounts in ${app}. It knows ${known === 0 ? "nobody's yet" : `those of ${many(known, "person", "people")}`}.`,
  beingDone: (n: number) =>
    `${many(n, "account has", "accounts have")} a yes and ${verb(n, "is", "are")} still to be done.`,
  waiting: (n: number) =>
    `${many(n, "account waits", "accounts wait")} for somebody's word. Nothing is done with ${verb(n, "it", "them")} until then.`,
  stopped: (app: string) => `Nothing is asked of ${app} until this is put right.`,

  preview: "What would be done",
  readAt: (at: string) => `Read ${at}.`,
  until: (at: string) => `You can say yes until ${at}.`,
  old: "That is too long ago to say yes to it.",
  outdated: "It is not what would be done any more.",
  saidYes: (at: string) => `Somebody said yes ${at} to what would be done. It is being done.`,
  none: "Nobody here has the app, and there is no account in it.",
  kinds: {
    asks: (n: number) =>
      n === 1
        ? "1 account needs somebody's word"
        : `${count.format(n)} accounts need somebody's word, one by one`,
    make: (n: number) => `${many(n, "person gets a new account", "people get a new account")}`,
    match: (n: number) => `${many(n, "person has one already", "people have one already")}`,
    change: (n: number) => `${many(n, "account is changed", "accounts are changed")}`,
    turn_off: (n: number) => `${many(n, "account is turned off", "accounts are turned off")}`,
    delete: (n: number) =>
      `${many(n, "account would be deleted", "accounts would be deleted")} for good`,
    delete_at_once: (n: number) =>
      `${many(n, "account is deleted", "accounts are deleted")} for good without another word`,
    of_nobody: (n: number) => `${many(n, "account is", "accounts are")} not known here`,
    not_told: (n: number) => `${many(n, "person gets", "people get")} none yet`,
    stays: (n: number) =>
      `${many(n, "account stays", "accounts stay")} as ${verb(n, "it is", "they are")}`,
    of_others: (n: number) =>
      `${many(n, "account has", "accounts have")} to do with somebody here and ${verb(n, "is", "are")} not theirs`,
    fits: (n: number) =>
      `${many(n, "account is", "accounts are")} as ${verb(n, "it", "they")} should be`,
  },
  about: {
    asks: () =>
      "A yes to the rest does not cover these. Each is asked about by itself, and nothing is done with it until then.",
    make: () => "",
    match: () =>
      "It becomes theirs here, gets our id for them where the app keeps one, and is kept as it should be from then on.",
    change: () => "",
    turn_off: () => "They can be turned on again.",
    delete: () => "That takes a yes of its own. A yes to the rest does not cover it.",
    delete_at_once: (aDay: number) =>
      `This happens as their turn comes, and at most ${count.format(aDay)} in a day. Some of these may have to wait: whatever is over that number is asked about first.`,
    of_nobody: () => "Hallkeep never touches them.",
    not_told: (_: number, app: string) =>
      `They have not said that their address is theirs, so ${app} is not told of them. They can say so on the page of their apps.`,
    stays: (_: number, app: string) =>
      `They are no longer theirs from here, and their people still have ${app}.`,
    of_others: () => "Nothing is done with them.",
    fits: () => "",
  },
  unread: (app: string, n: number) =>
    `${app} counts ${many(n, "account", "accounts")} more than it shows. Until it shows all, nobody new gets one, since they may have one already.`,
  leftOut: (app: string, n: number) =>
    `The list that ${app} gives leaves out ${many(n, "account", "accounts")} that Hallkeep knows. It may leave out others too.`,
  there: (app: string) => `In ${app}:`,
  noName: "without a name",
  closed: "turned off",
  strange: (address: string) => `${address} is not known as theirs.`,
  others: (names: string) => `It has to do with ${names} too.`,
  fields: {
    external_id: "Our id",
    user_name: "User name",
    address: "Address",
    name: "Name",
    given_name: "First name",
    family_name: "Last name",
    open: "Turned on",
  } as Record<string, string>,
  empty: "nothing",
  becomes: (from: string, to: string) => `${from} becomes ${to}`,
  more: "Show more",

  loses: (app: string, n: number) =>
    `${many(n, "person loses their", "people lose their")} account in ${app}`,
  tickFirst: "Tick the box first: they are turned off as soon as you say yes",
  yes: {
    first: (app: string) => `Yes, look after the accounts in ${app}`,
    few: (n: number) =>
      n === 1 ? "Yes, look after this account" : `Yes, look after these ${n} accounts`,
    does: (does: string[]) => `Yes: ${list.format(does)}`,
    make: (n: number) => `make ${count.format(n)}`,
    match: (n: number) => `keep ${count.format(n)}`,
    change: (n: number) => `change ${count.format(n)}`,
    turn_off: (n: number) => `turn off ${count.format(n)}`,
  },
  saying: "Saying yes…",
  nothing: "There is nothing here to say yes to.",
} as const;
