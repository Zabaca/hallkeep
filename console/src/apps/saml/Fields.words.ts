import { sources } from "./BySaml.words.ts";

export const words = {
  id: "What the app calls itself",
  idHelp: "Also called entity ID, audience or issuer.",
  noId: "Say what the app calls itself. It shows it beside its settings for signing in.",
  address: "Where it takes answers",
  addressHelp: "Also called ACS URL or reply URL. People are sent there, with who they are.",
  noAddress: "Say where the app takes answers.",
  notWhole: "This is no whole address. It looks like https://notes.example.com/saml.",
  fragment: "Take out the # and what follows it: an address to answer at has no such part.",
  named: "Take out what stands before the @: an address here holds no name and no password.",
  number: (n: number) =>
    `Its metadata calls this address ${n}, and a request can ask for it by that.`,
  naming: {
    legend: "What does it know people by?",
    address: "Their email address. Most apps do.",
    permanent: "An ID that never changes. For an app that asks for “persistent”.",
    note: "This decides who somebody is there. Changed later, the app takes them for somebody new.",
  },
  attributes: "What else it is told of people",
  attributesHelp: "The app says which it wants, and what it calls them.",
  noAttribute: "Say what the app calls it, or remove it.",
  twice: "The app is told something by this name already. Remove one, or call it something else.",
  nth: (n: number) => `What the app calls it, ${n}`,
  from: (n: number) => `What it is, ${n}`,
  source: (from: string) => sources[from] ?? from,
  sources: Object.keys(sources),
  remove: "Remove",
  removeOf: (n: number) => `Remove what it is told, ${n}`,
  more: "Something else",
  signed: {
    legend: "What is signed",
    both: "The answer, and what it says of the person. Most apps take this.",
    answer: "The answer alone",
    assertion: "What it says of the person alone",
  },
  checks: "Its requests have to be signed",
  checksNote:
    "Only for an app that sends them by redirect. Slack, for one, posts them: with this on, nobody would get in.",
  certificates: "The certificates that it signs with",
  certificatesHelp: "The text of each, with its first and its last line.",
  anyway: "People get in also where it asks for more than they have",
  anywayNote:
    "For an app that cannot be told to ask for less. If it asks for a second step, people get in without one, unless your own rules ask.",
} as const;
