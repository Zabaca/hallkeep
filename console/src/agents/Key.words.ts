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
      "It changes everything but who is an owner. Waiting for a yes is turned off in Settings, so it does most risky things at once.",
    owner:
      "It changes everything, also who is an owner. What is risky waits until a person says yes.",
    ownerNoWait:
      "It changes everything, also who is an owner. Waiting for a yes is turned off in Settings, so it does most risky things at once.",
  },
  /** Of an app that lets its own key make customers, wherever a key for it is chosen or shown. */
  unasked: (app: string) =>
    `With a key for ${app}, its server makes customers without asking anybody: that is turned on at the app.`,
  apps: "Only these apps",
  appsHelp:
    "It then changes these apps and nothing else. With none ticked it is not limited to any.",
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
      ? "The key it has now goes on working until you end it. Once the new one is saved, the next page offers to."
      : "The keys it has now go on working until you end them. Once the new one is saved, the next page offers to.",
  /** For a key that leaked: one way does both. */
  end: (n: number) =>
    n === 1
      ? "End the old key at once: it leaked, or it is lost"
      : "End the old keys at once: one leaked, or is lost",
  stops: (agent: string) =>
    `Whatever still uses it stops the moment the new key is made. So ${agent} waits for the new one.`,
  submitAndEnd: (n: number) =>
    n === 1 ? "Make the key and end the old one" : "Make the key and end the old ones",
  others: "Keys that it made for other agents go on. To stop those too, end the agent.",
  ended: (n: number) => (n === 1 ? "The old key is ended." : "The old keys are ended."),
  kept: "The old key could not be ended, and may still work. The next page offers it again.",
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
    change: "Change the apps",
  },
  /** How long it works, said above the button. */
  until: (date: string, where: string) => `The key works until ${date}${where}.`,
  everyApp: ", for every app",
  chosenApps: (n: number) => (n === 1 ? ", for 1 app" : `, for ${n} apps`),
  changeDays: "Change how long",
  inEveryApp: "Changes things, in every app unless you choose some under Advanced",
  labels: {
    name: "Name",
    may: "What it may do",
    apps: "Only these apps",
    days: "How long",
    end: "End the old key",
  },
  label: "key",
  works: (date: string) => `The key works until ${date}.`,
  server: "Hallkeep's address",
  line: "line to paste",
  address: "address",
  paste: "Paste this into the terminal where the agent runs",
  other: "Other ways",
  alone: "The key alone",
  whoami:
    "Then “hallkeep whoami” there says who it is. A terminal remembers what was typed into it, this key too. Where the agent reads its settings from a file, put HALLKEEP_SERVER and HALLKEEP_KEY into that file instead.",
  api: "Writing a program of your own instead? All that it can ask is in",
  apiLink: "the description for programmers",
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
