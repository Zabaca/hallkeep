export const words = {
  title: "Add an app with SAML",
  /** What it is called in a sentence before anybody has said its name. */
  app: "the app",
  here: "2. Tell Hallkeep about the app",
  added: (app: string) => `${app} is added. Now try it.`,
  isHere:
    "An app with the same id is here already with this address. Open it to see how it is connected.",
  launchHelp:
    "Where “my apps” leads. Left empty, it signs people in and sends them to where the app takes answers.",
  name: "Its short name",
  nameHelp: "For commands and files. Left empty, it is made of what the app is called.",
  labels: {
    id: "What the app calls itself",
    addresses: "Where it takes answers",
    numbers: "The numbers of its addresses",
    naming: "What it knows people by",
    attributes: "What else it is told of people",
    signed: "What is signed",
    checks: "Its requests have to be signed",
    certificates: "The certificates that it signs with",
    anyway: "People get in also where it asks for more than they have",
    title: "What it is called",
    account: "Whether it is another account",
    launch: "Where people open it",
    name: "Its short name",
    who: "Who can use it",
    fromFile: "What its file filled in",
  },
} as const;
