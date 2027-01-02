import { words as time } from "../lib/time.words.ts";

/** As many apps as are named under a group before the rest are counted. */
const NAMED = 5;
const list = new Intl.ListFormat(time.locale);

export const words = {
  title: "Add someone",
  detail: "Each gets a link that works once, for seven days.",
  kind: "Person",
  form: "The new people",
  addresses: "Email address",
  addressesHelp: "One, or several at once: paste a list.",
  groups: "Groups they join",
  groupsHelp: "A group gives them its apps.",
  noGroups: "There are no groups yet.",
  /** Under a group. */
  opens: (apps: readonly string[]) => {
    if (apps.length === 0) return "Opens no app";
    const more = apps.length - NAMED;
    return `Opens ${list.format(more > 0 ? [...apps.slice(0, NAMED), `${more} more`] : apps)}`;
  },
  name: "Their name",
  nameHelp: "Only when you add one person. Otherwise they give it when they join.",
  role: "Role in Hallkeep",
  roleHelp: "A member only opens apps. The others can see or change things here.",
  byHand: "I will pass the link on myself",
  byHandNote: "No letter is sent.",
  noMail: "No mail server is set up, so no letter can be sent. You get a link to pass on.",
  noMailHow: "To send letters, name a mail server with this command:",
  noMailCommand: "hallkeep mail change --host HOST --sender ADDRESS",
  send: (n: number) => (n > 1 ? `Send ${n} invitations` : "Send the invitation"),
  make: (n: number) => (n > 1 ? `Make ${n} links` : "Make the link"),
  busy: "Adding…",
  nothingTyped: "Type an email address",
  sending: (done: number, of: number) => `Adding ${done + 1} of ${of}…`,
  sent: (done: number, of: number) => `${done} of ${of} sent`,
  notAddress: (address: string) => `${address} is not an email address`,
  done: {
    all: (who: readonly string[]) =>
      who.length === 1
        ? `${who[0]} is invited`
        : who.length === 2
          ? "Both are invited"
          : `All ${who.length} are invited`,
    some: (n: number, of: number) => `${n} of ${of} invited`,
    none: "Nobody was invited",
    letter: (address: string) => `A letter with the link is on its way to ${address}.`,
    letterHelp: "If it does not arrive, open the invitation to see what the mail server said.",
    instead: "Make a link to hand on instead",
    insteadHelp:
      "A link that you make takes the place of the one in the letter, which stops working.",
    making: "Making it…",
    lost: (address: string) => `The link for ${address} was shown before, and is not shown again.`,
    unseen: (address: string) => `Nobody saw the link for ${address}.`,
    another: "Make a new link",
    link: "invitation link",
    links: "invitation links",
    passOn: (n: number) =>
      n === 1
        ? "Pass it on to the person it is for, and to nobody else: whoever has it can join with it."
        : "Pass each on to the person it is for, and to nobody else: whoever has a link can join with it.",
    saved: (n: number) =>
      n === 1 ? "You saved the link. It is not shown again." : "You saved the links.",
    notTried: (n: number) => (n === 1 ? "1 was not tried" : `${n} were not tried`),
    refused: "Not invited",
    isNot: "is not an email address",
    letters: (n: number) => `${n} letters with links are on their way.`,
    whom: "See to whom, or make a link instead",
    linkInstead: "Link instead",
    linkInsteadSaid: (address: string) => `Link instead for ${address}`,
    openSaid: (label: string, address: string) => `${label}: ${address}`,
    again: "Try those again",
    more: "Add more people",
    close: "Done",
    open: "Open the invitation",
    openPerson: "Open their page",
    looking: "Looking…",
    notFound: "It is not there any more.",
  },
} as const;
