export const words = {
  kind: "Agent",
  name: "Name",
  nameHelp: "Such as deploy-agent. It stands in the audit log beside all that it does.",
  called: (name: string) => `It will be called ${name}.`,
  noName: "Give it a name with a letter or a digit in it.",
  taken: {
    title: "There is an agent of that name already",
    detail: "",
    fix: "Choose another name, or open that agent and make it a new key.",
  },
  may: "What it may do",
  role: {
    auditor: "Only reads",
    admin: "Changes things, as an admin does",
    owner: "Changes everything, also who is an owner",
  },
  asAgent: "Changes things, as the agent does",
  note: {
    auditor: "It can look at everything here, and change nothing.",
    admin:
      "It changes everything but who is an owner. What is risky waits until a person says yes.",
    adminNoWait:
      "It changes everything but who is an owner. Nothing waits for a person: that is turned off in Settings.",
    owner:
      "It changes everything, also who is an owner. What is risky waits until a person says yes.",
    ownerNoWait:
      "It changes everything, also who is an owner. Nothing waits for a person: that is turned off in Settings.",
  },
  apps: "Only these apps",
  appsHelp: "It then changes these apps and nothing else. With none ticked it is not narrowed.",
  days: "How long the key works",
  day: (n: number) => (n === 365 ? "One year" : n === 1 ? "1 day" : `${n} days`),
  form: "Add an agent",
  submit: "Add the agent",
  busy: "Adding…",
  newForm: "A new key",
  newSubmit: "Make the key",
  newBusy: "Making…",
  /** Of a new key for an agent that has one. */
  old: (n: number) =>
    n === 1
      ? "The key it has now goes on working until you end it. End it once the new one is in place."
      : "The keys it has now go on working until you end them. End them once the new one is in place.",
  idle: (n: number) =>
    n === 1
      ? "The key it has now does nothing at the moment. It can work again when whoever made it may do this again, so end it if you do not want that."
      : "The keys it has now do nothing at the moment. They can work again when whoever made them may do this again, so end them if you do not want that.",
  /** Where the form starts from, said before anything is pressed. */
  from: {
    reads: (date: string) => `Filled in as the key of ${date}, which only reads.`,
    admin: (date: string) =>
      `Filled in as the key of ${date}, which was made to change everything but who is an owner.`,
    owner: (date: string) =>
      `Filled in as the key of ${date}, which was made to change everything, also who is an owner.`,
    apps: (date: string) => `Filled in as the key of ${date}, which was for these apps alone:`,
    gone: (date: string) =>
      `The apps that the key of ${date} was for are gone. So this one only reads, unless you choose otherwise.`,
    days: (n: number) => `It works for ${n === 1 ? "1 day" : `${n} days`}, as that one did.`,
    change: "Change the apps or how long",
    changeDays: "Change how long",
  },
  inEveryApp: "Changes things, in every app unless you choose some under Advanced",
  labels: { name: "Name", may: "What it may do", apps: "Only these apps", days: "How long" },
  label: "key",
  works: (date: string) => `The key works until ${date}.`,
  server: "Hallkeep's address",
  line: "line to paste",
  address: "address",
  paste: "Paste this where the agent runs",
  whoami:
    "Then “hallkeep whoami” there says who it is. A shell keeps the line in its history: where a file of settings is used, put HALLKEEP_SERVER and HALLKEEP_KEY there instead.",
  api: "A program that asks the API itself finds all of it described at",
  apiLink: "the API description",
  made: (name: string) => `${name} has a new key`,
  added: (name: string) => `${name} was added`,
  /** When the key that nobody saw is ended, and the next one takes a sign-in first. */
  notYet: {
    title: "The lost key is ended, and the new one is not made yet",
    detail: "Making it takes a sign-in from the last 15 minutes.",
    fix: "Sign in again, then open the agent and make it a new key.",
  },
  above: "Only an owner can make a key for this agent.",
  over: "This agent has ended. Add a new one for the same work.",
} as const;
