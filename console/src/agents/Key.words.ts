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
  day: (n: number) => (n === 365 ? "One year" : `${n} days`),
  form: "Add an agent",
  submit: "Add the agent",
  busy: "Adding…",
  newForm: "A new key",
  newSubmit: "Make the key",
  newBusy: "Making…",
  /** Of a new key for an agent that has one. */
  old: "The key it has now goes on working until you end it. End it once the new one is in place.",
  labels: { name: "Name", may: "What it may do", apps: "Only these apps", days: "How long" },
  label: "key",
  works: (date: string) => `The key works until ${date}.`,
  server: "Hallkeep's address",
  paste: "Paste this where the agent runs",
  whoami: "Then “hallkeep whoami” there says who it is.",
  api: "A program that asks the API itself finds all of it described at",
  apiLink: "the API description",
  made: (name: string) => `${name} has a new key`,
  above: "Only an owner can make a key for this agent.",
  over: "This agent has ended. Add a new one for the same work.",
} as const;
