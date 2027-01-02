export const words = {
  names: { google: "Google", github: "GitHub", open_id: "OpenID Connect", saml: "SAML" },
  and: " and ",
  /* The line in Settings. */
  now: {
    none: "None",
    on: (names: string, several: boolean) => `${names} ${several ? "are" : "is"} on`,
    off: (count: number) => (count === 1 ? "1 set up, not on" : `${count} set up, none on`),
  },
  list: {
    none: "Nobody comes in by another login",
    on: (names: string) => `People can come in with ${names}`,
    what: "Another login server whose word for who somebody is you take, such as Google.",
    label: "Outside logins",
    add: (name: string) => `Add ${name}`,
    more: "More",
    openId: "Any OpenID Connect",
    cannot: "Only an owner or an admin sets one up.",
    noneOn: "Nobody can sign in by these yet: none is on. Open one to see what is to be done next.",
  },
  state: {
    missing: "Off, not set up",
    untried: "Off, not tried",
    ready: "Off",
    on: "On",
  },
  add: {
    title: (name: string) => `Add ${name}`,
    form: (name: string) => `Add ${name}`,
    domain: "Your company's domain at Google",
    domainHelp: "Such as example.com. Only its accounts come as far as the door.",
    anybody: "Who has an account that counts",
    everybody: "Everybody with a Google account instead",
    everybodyNote: "They can then reach the page that says you do not know them.",
    address: "Its address",
    addressHelp:
      "What it calls itself, such as https://login.example.com. Hallkeep reads the rest from it.",
    noDomain: "Give your company's domain, or tick the box.",
    noAddress: "Give the address of that server.",
    both: "Give a domain or tick the box, not both.",
    submit: "Add it and get the return address",
    busy: "Adding…",
    notYet:
      "Adding it changes nothing for anybody yet. Nobody can sign in by it until somebody has tried it and an owner has turned it on.",
    sameServer: (title: string) =>
      `The login "${title}" leads to the same server. Whoever connects by this one is not known by that one any more.`,
  },
  one: {
    under: {
      missing: "Off. The client ID or the secret is not here yet.",
      untried: "Off. Nobody has tried it since it was last changed.",
      ready: (when: string) => `Off. It was tried ${when}.`,
      on: "On. People sign in with it.",
    },
    returnTitle: (name: string) => `Give ${name} this return address`,
    returnLabel: "Return address",
    clientId: "Client ID",
    secret: "Client secret",
    secretKept: "Leave it empty to keep the one that is there. It is never shown.",
    secretNone: "It is kept sealed, and never shown again.",
    secretAgain: "Type the secret again.",
    letInMeanwhile:
      "Somebody else let everybody in meanwhile. Say whether that stays, then save again.",
    tryTitle: "Try it",
    tryIt: "Try it with an account of yours",
    tryAgain: "Try it again",
    tryNote:
      "It opens in a tab of its own. Nobody is signed in and nothing is connected by it. When you are back here, this page says that it was tried, and an owner can turn it on.",
    settings: "Settings",
    set: "What is set",
    save: "Save",
    busy: "Saving…",
    form: (name: string) => `Settings of ${name}`,
    whileOn:
      "While it is on, only what it is called and its secret change. Turn it off for the rest.",
    ownerSecret: "Another secret for one that is on takes an owner.",
    domain: "Your company's domain at Google",
    everybody: "Everybody with a Google account",
    letsIn: "Who may come in",
    hereOrInvited: "People who are here or invited",
    anyone: "Everybody who comes by it",
    anyoneNote: "They become a plain member, with no app, group or role.",
    keepAnyone: "Another client ID",
    keepAnyoneLabel: "Keep letting in everybody who comes by it",
    keepAnyoneHelp:
      "Some servers give the same person another name for each client ID, and nobody whose membership ended is known again. So nobody new comes in by it, unless you say it again here.",
    title: "What it is called",
    titleHelp: "On the button that people press.",
    claim: "A claim that everybody must have",
    claimHelp: "One that only the admin of that server sets. Leave both empty to ask for none.",
    claimIs: "What it has to say",
    claimBoth: "Give both the claim and what it has to say, or neither.",
    cannot: "Only an owner or an admin changes it.",
    remove: (name: string) => `Remove ${name}`,
    removing: "Removing…",
    removeChanged:
      "Somebody changed it meanwhile, and nothing was removed. What goes with it is read again: look at it, and press once more if it is still to go.",
    removeTitle: (name: string) => `Remove ${name}?`,
    removeLost: "Its settings and its secret. One that is made again has another return address.",
    removePeople: (count: number) =>
      count === 1 ? "1 person loses this way in." : `${count} people lose this way in.`,
    removeConnected:
      "Whoever had connected their account by another login at the same server before connects it there again.",
    removeAgents: (count: number) =>
      count === 1
        ? "1 agent that it let in goes on, and can no longer be found by it."
        : `${count} agents that it let in go on, and can no longer be found by it.`,
    keep: (name: string) => `Keep ${name}`,
    removed: (name: string) => `${name} is removed`,
  },
  leads: {
    server: "Server",
    signIn: "People sign in at",
    setUp: "Set up by",
    tried: "Tried by",
    triedOn: (who: string, date: string) => `${who} on ${date}`,
    agent: (name: string) => `the agent ${name}`,
    operator: "somebody at the machine",
    gone: "somebody whom the audit log does not have any more",
  },
  on: {
    title: "Turn it on",
    leads: "Where it leads",
    invited:
      "While it is on, somebody new joins by it only with an invitation, and gets what that says.",
    believed:
      "Whoever runs that server can come in as anybody who is connected to it, owners too, and do all that they can. Nobody who comes by it is asked for a second step.",
    before: (count: number) =>
      count === 1
        ? "1 person is connected to it from before, and it signs them in at once."
        : `${count} people are connected to it from before, and it signs them in at once.`,
    rulesTake: "The sign-in rules take an outside login from then on.",
    second:
      "It stays off while the sign-in rules ask for a second step: nobody is asked for one who comes by an outside login.",
    rules: "The sign-in rules",
    owner: "Only an owner turns it on.",
    turnOn: (name: string) => `Turn on ${name}`,
    turning: "Turning on…",
    turned: (name: string) => `${name} is on`,
  },
  /* What is to be known of the customers of an app to which it is open. How many come by it is not told here. */
  customers: {
    on: (apps: string) =>
      `It is open to the customers of ${apps}, so their people come in by it too, and sessions of theirs from before count again. How many that are is not known here.`,
    off: (apps: string) =>
      `The customers of ${apps} come in by it too, and do not while it is off. How many that are is not known here.`,
    remove: (apps: string, name: string) =>
      `It is open to the customers of ${apps}. Close ${name} to them first, over the API: until then it is not removed.`,
    removeGone:
      "If it was ever open to the customers of an app, every account that their people connected goes for good, also for a login like it that is made later. Whether there are any is not known here.",
  },
  off: {
    title: "Turn it off",
    letIn: "Whom it let in",
    does: "It works at once. Whoever is signed in by it alone is asked to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.",
    nobody: "Nobody is connected to it.",
    connected: (count: number) =>
      count === 1 ? "1 person is connected to it." : `${count} people are connected to it.`,
    noWay: (count: number) =>
      count === 1
        ? "1 of them has nothing else to sign in with, and needs a recovery."
        : `${count} of them have nothing else to sign in with, and need a recovery.`,
    setsUp: (count: number) =>
      count === 1
        ? "1 of them has to set something up first."
        : `${count} of them have to set something up first.`,
    lately: (count: number) => `Not counted: ${count} who joined or came back in the last 7 days.`,
    notSaid: (count: number) => `Not counted: ${count} whose address is not said to be theirs.`,
    who: "Who is connected",
    lastOne:
      "It is the only one that is on, so the sign-in rules stop naming an outside login with it.",
    agents: "Agents that it let in",
    agentsHelp: (count: number) =>
      count === 1 ? "It goes on unless you end it." : `${count} go on unless you end them.`,
    end: (name: string) => `End ${name}`,
    goOn: (count: number) =>
      count === 1 ? "1 agent that it let in goes on." : `${count} agents that it let in go on.`,
    more: "Whoever came in by it may also have invited somebody or made them an admin.",
    log: "See what was done in the audit log",
    endThem: (count: number) => (count === 1 ? "End that agent" : `End these ${count} agents`),
    ending: "Ending…",
    ended: (count: number) => (count === 1 ? "The agent is ended" : `${count} agents are ended`),
    turnOff: (name: string) => `Turn off ${name}`,
    turning: "Turning off…",
    turned: (name: string) => `${name} is off`,
  },
} as const;
