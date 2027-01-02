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
  /** Said before anything is connected, and for as long as nobody has said whose the workspace is. */
  closesNone: (app: string, own: string) =>
    `Hallkeep closes no account by itself before somebody has said that nobody outside ${own} uses the same workspace of ${app}. Until then it asks about the account of whoever loses ${app} here, which stays open until somebody has answered.`,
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
  forgets: (app: string, known: number) =>
    `At another address Hallkeep knows nothing any more of the accounts that it looks after now, those of ${many(known, "person", "people")}. They stay in ${app} as they are, and nothing here closes them after that, also when their person leaves.`,
  haveRead: "I have read this",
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
  tryNow: "Try it now",
  tryNowHelp:
    "If it was tried a few minutes ago, or the app asked to wait, that time goes by first.",
  ended: (app: string, at: string) =>
    `${app} did not give its list, and Hallkeep stopped trying ${at}. Nothing was changed by it. You can have it read again below.`,

  now: (app: string, known: number | undefined) => {
    const says = `Hallkeep looks after the accounts in ${app}`;
    if (known === undefined) return `${says}.`;
    return known === 0
      ? `${says}, and has none to look after yet.`
      : `${says}, for ${many(known, "person", "people")}.`;
  },
  beingDone: (n: number) =>
    `${many(n, "account has", "accounts have")} a yes and ${verb(n, "is", "are")} still to be done.`,
  waiting: (n: number) =>
    `${many(n, "account waits", "accounts wait")} for somebody's word. Nothing is done with ${verb(n, "it", "them")} until then.`,
  notTold: (app: string, n: number, isAll: boolean) =>
    `${app} is not told of ${isAll ? "" : "at least "}${many(n, "person", "people")} yet: they have not shown here that their address is theirs. An account that they have there stays as it was. Once they have shown it, on the page of their apps, Hallkeep goes on by itself.`,
  /** Where not all of them were read, so that nobody knows how many need which. */
  goNoFurther: (app: string, n: number) =>
    `${many(n, "account goes", "accounts go")} no further by ${n === 1 ? "itself" : "themselves"}: somebody's word is missing, or ${app} did not take what it was sent.`,
  undone: (app: string, n: number, isAll: boolean) =>
    `${isAll ? "" : "At least "}${many(n, "account", "accounts")} could not be made or changed in ${app}:`,
  undoneFix: (app: string) =>
    `Put it right in ${app}. Then see what differs now, and say yes to it.`,
  stopped: (app: string) => `Nothing is asked of ${app} until this is put right.`,

  preview: "What would be done",
  readAt: (at: string) => `Read ${at}.`,
  until: (at: string) => `You can say yes until ${at}.`,
  old: "That is too long ago to say yes to it.",
  replaced:
    "The accounts were read again meanwhile, so what stood here is not what would be done any more.",
  seeNew: "See what would be done now",
  outdated: "It is not what would be done any more.",
  saidYes: (at: string) => `Somebody said yes ${at} to what would be done.`,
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
    not_told: (n: number) => `${many(n, "person has", "people have")} yet to show their address`,
    address_taken: (n: number) =>
      n === 1
        ? "1 person's address is taken by an account that is not theirs"
        : `${count.format(n)} people's addresses are taken by accounts that are not theirs`,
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
      `They have not shown here that their address is theirs, so ${app} is not told of them. No account is made for them, and one that they have stays as it was. They can do that on the page of their apps.`,
    address_taken: (_: number, app: string) =>
      `Give the account its own address in ${app}, or the person another one here.`,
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
  saidNotTheirs: (name: string) => `Somebody had said that this is not ${name}'s account.`,
  denied: (n: number) =>
    `Of ${count.format(n)} somebody had said that ${verb(n, "it is", "they are")} not theirs`,
  takesBack: "A yes to it takes that back.",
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
