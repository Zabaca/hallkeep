const apps = (n: number) => (n === 1 ? "1 app" : `${n} apps`);

export const words = {
  kind: "Person",
  you: "This is you.",
  above: "Only someone with their role or a higher one can change anything about them here.",
  date: {
    title: "Leaves on a date",
    leaves: (when: string) => `Leaves ${when}.`,
    by: (name: string) => `Set by ${name}. Until then nothing changes, and nobody tells them.`,
    mine: (name: string) => `Set by ${name}. Until then nothing changes.`,
    held: (when: string) =>
      `Was to leave ${when}, and is the only owner, so nothing was done. Make somebody else an owner, then set a date again or end the membership.`,
    decided:
      "Somebody else set this date, so you cannot take it back or move it. Ask another person who may end your membership: an owner, or an admin if you are not an owner.",
    stays: "Take the date back",
    taking: "Taking it back…",
    you: "you",
  },
  leaving: {
    title: "Leaving",
    detail: "Ends their membership and their access to apps. What will end is listed first.",
    self: "Ends your membership and your access to apps. What will end is listed first.",
  },
  leave: (name: string) => `${name} is leaving`,
  leaveSelf: (organization: string) => `Leave ${organization}`,
  opens: {
    title: (n: number | undefined, more: boolean) =>
      n === undefined ? "What they can open" : `Can open ${more ? "more than " : ""}${apps(n)}`,
    none: "They can open no app yet",
    noneHelp: "Put them in a group that opens one, or give them access on the app's page.",
    through: (group: string) => `through ${group}`,
    given: "given to them",
    as: (role: string) => `as ${role}`,
    refused: "Given to them, but does not open now",
  },
  groups: {
    title: "Groups",
    none: "They are in no group",
    remove: "Take out",
    removeSaid: (group: string) => `Take out of ${group}`,
    removing: "Taking out…",
    put: "Put in a group",
    putIn: "Put in",
    putInSaid: (group: string) => `Put in ${group}`,
    putting: "Putting in…",
    all: "They are in every group there is.",
    groups: "The groups they could be put in",
  },
  signing: {
    title: "Signing in",
    theirs: "What they have set up to sign in with is theirs. An organization is not told.",
    yours: "What you have set up to sign in with is yours. An organization is not told.",
    shownTheirs:
      "Some apps let nobody in whose address was never shown to be theirs. They do that themselves, under How you sign in.",
    shownYours:
      "Some apps let nobody in whose address was never shown to be theirs. You show yours under How you sign in.",
    lastOpened: (app: string, when: string) => `The last app they opened was ${app}, ${when}.`,
    lastWith: (app: string, when: string, means: string) =>
      `The last app they opened was ${app}, ${when}, after signing in with ${means}.`,
    nothingYet: "No app opened by them is in the log.",
    noAddress: (app: string) =>
      `${app} was told no address for them then: they had not shown that the one here is theirs. Some apps let nobody in without one.`,
    // The same whether it is shown elsewhere or not: else whoever may write an address would learn whose it is.
    notSaid: (app: string) =>
      `As far as the log tells since they opened ${app}, they have not said yet that the address here is theirs. Apps are told none until they do, and some let nobody in without one. They are asked when they open one, or went on without it.`,
    means: {
      passkey: "a passkey",
      password: "a password",
      email_code: "a code sent by mail",
      totp: "a code from an authenticator app",
      recovery_code: "a recovery code",
      outside_login: "another login",
      outside_login_of_app: "the app's login at Google or GitHub",
    } as Record<string, string>,
  },
  recovery: {
    title: "They cannot sign in",
    detail:
      "First make sure that it is really them, for example by calling them. A link goes to their own address, if they have shown that it is theirs, and nobody here sees it. It works once, for an hour, or for seven days if they have never signed in here. Starting it says that you know it is them, and takes the place of their second step here.",
    send: (name: string) => `Send ${name} a recovery link`,
    sending: "Starting…",
    started: (when: string, by: string) => `A recovery was started ${when} by ${by}.`,
    until: (when: string) =>
      `The link works until ${when}. If the letter could not go at once, the time counts from when it goes.`,
    // The same for everybody: who has shown no address, or is disabled, is not said here.
    noLetter:
      "If no letter comes, stop this one and send another. If the next one does not come either, whoever runs Hallkeep has to help, and can see whether they are disabled. Taking them out and inviting them again is the last way: every app then takes them for somebody new.",
    stop: "Stop it",
    stopping: "Stopping…",
    stopped:
      "Stopped. No letter or link of it works from now on. What was done with it before is not undone.",
    you: "you",
    someone: "someone",
    self: "Nobody starts a recovery for themselves. Change how you sign in on your own page, and if you are locked out, another admin starts one for you, or whoever runs Hallkeep does.",
    selfLink: "How you sign in",
    noMail: "No recovery can be started here: whoever runs Hallkeep has named no mail server.",
  },
  lately: "What happened lately",
  advanced: {
    name: "What they are called",
    givenName: "First name",
    familyName: "Last name",
    partsHelp: "Some apps want the two apart. Both may be empty.",
    address: "Address",
    addressHelp: "Apps are told an address once it has been shown to be theirs.",
    save: "Save",
    busy: "Saving…",
    form: "Their names and address",
    changed: (when: string, by: string | undefined) =>
      by === undefined
        ? `Name or address last written ${when}.`
        : `Name or address last written ${when} by ${by}.`,
    asked: "They are asked when they next open an app that uses it, or on the page of their apps.",
    noServer:
      "They are asked when they next open an app that uses it, or on the page of their apps. Whoever runs Hallkeep has named no mail server for codes, so they can say yes only if it is shown to be theirs already.",
    role: "Role in Hallkeep",
    outside: "Outside id",
    outsideHelp: "What another system calls them. It is set through the API, and kept as it is.",
    none: "None",
    copy: (id: string) => `hallkeep person show ${id}`,
  },
  role: {
    give: "Give a role",
    giveIt: (role: string) => `Give the ${role} role`,
    giving: "Giving…",
    can: {
      auditor: "An auditor sees everything here and changes nothing.",
      helper: "A helper sees everything here, and can start a recovery for someone.",
      admin: "An admin changes the settings, the people, groups, apps and access.",
      owner: "An owner is an admin whom only another owner can change.",
    } as Record<string, string>,
    take: (role: string) => `Take the ${role} role`,
    title: (role: string, name: string) => `Take the ${role} role from ${name}?`,
    lost: {
      auditor: "They can no longer see the organization, its people or its log.",
      helper: "They can no longer see the organization, or start a recovery.",
      admin: "They can no longer change settings, people, groups, apps or access.",
      owner: "Only another owner can give it back.",
    } as Record<string, string>,
    keys: "Keys that they made can do no more than they can, from now on.",
    yes: (role: string) => `Yes, take the ${role} role`,
    busy: "Taking…",
    no: "Keep it",
    lowered: (agents: string) => `The keys of ${agents} can do less from now on.`,
  },
} as const;
