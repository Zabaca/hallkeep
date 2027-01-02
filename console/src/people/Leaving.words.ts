const count = (n: number, one: string, many: string) => (n === 1 ? `1 ${one}` : `${n} ${many}`);

/** About somebody else. */
const them = {
  title: (name: string) => `What ends when ${name} leaves`,
  /** What the one line begins with, before how many apps and groups. */
  first: "their membership",
  once: {
    title: "What ends at once",
    membership: (organization: string) => `Their membership of ${organization}.`,
    groups: (n: number, groups: string) =>
      `Their place in ${n === 1 ? groups : `${n} groups: ${groups}`}.`,
    apps: (n: number, apps: string) => `Their access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    noApps: "They can open no app.",
    appsUnread: "Hallkeep could not read what they can open.",
    signIns: "Their sign-ins to apps, with what renews them.",
    keeps: (apps: string) =>
      `They have ${apps} by another way as well. They keep that, and the account that they have there.`,
    closes: (apps: string) =>
      `Hallkeep closes their accounts in ${apps}, where they then have the app by no other way.`,
    asks: (apps: string, ofOwner: boolean) =>
      ofOwner
        ? `Their accounts in ${apps} stay open until an owner says yes: for an owner only an owner's word counts, and none has said that the workspace there is this organization's alone.`
        : `Their accounts in ${apps} stay open until somebody says yes: nobody has said that the workspace there is this organization's alone.`,
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made stop working: those of ${agents}.`,
    requests: (n: number, agents: string) =>
      n === 1
        ? `1 request of ${agents} that waits for a yes is over.`
        : `${n} requests of ${agents} that wait for a yes are over.`,
    invitations: (n: number) =>
      n === 1
        ? "1 invitation they sent stops working until somebody sends it again."
        : `${n} invitations they sent stop working until somebody sends them again.`,
    stays:
      "The audit log and what they made inside apps stay. They come back only by invitation, with nothing but what it gives.",
  },
  hand: {
    title: "Left for you",
    accounts:
      "Removing their accounts inside apps: the report lists them. If they have an app through another organization too, it is the same account. Ask them before you remove it. An app's own session goes on until it ends it, and for up to five minutes one that checks tokens by itself may accept them.",
    keys: (agents: string) => `Making new keys for what runs with those of ${agents}.`,
    logins: (logins: string) =>
      `Looking at what they put into ${logins}: it may still be in their hands.`,
    loginsUnknown: (logins: string) =>
      `Finding out whose server ${logins} leads to: Hallkeep does not know who chose it.`,
    files: (files: string) =>
      `Taking them out of ${files}: its next plan is refused while it names them.`,
    planned: (files: string) =>
      `Taking them out of ${files} before a text that names them is applied.`,
    unknown: (files: string) =>
      `Looking in ${files} for them: Hallkeep does not know who is named there.`,
  },
  ask: (name: string) => `End ${name}'s membership now?`,
  yes: (name: string) => `Yes, end ${name}'s membership`,
  askOn: (name: string) => `Set a date on which ${name}'s membership ends?`,
  endsThen: "What ends then",
  today: "This is what they have today. What they get until then ends too.",
  until:
    "Until then nothing of theirs changes, and nobody tells them. The end begins then, and takes longer where many leave at one moment.",
  /** Whoever has a role reads people and the log, and so also their own date. */
  sees: (name: string, role: string) => `${name} is ${role} here and can see this date.`,
};

/**
 * The same, to whoever is leaving. Their console goes with them, so what is left to do is left for
 * somebody else.
 */
const you: typeof them = {
  title: () => "What ends when you leave",
  first: "your membership",
  once: {
    title: "What ends at once",
    membership: (organization) => `Your membership of ${organization}.`,
    groups: (n, groups) => `Your place in ${n === 1 ? groups : `${n} groups: ${groups}`}.`,
    apps: (n, apps) => `Your access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    noApps: "You can open no app.",
    appsUnread: "Hallkeep could not read what you can open.",
    signIns: "Your sign-ins to apps, with what renews them.",
    keeps: (apps) =>
      `You have ${apps} by another way as well. You keep that, and the account that you have there.`,
    closes: (apps) =>
      `Hallkeep closes your accounts in ${apps}, where you then have the app by no other way.`,
    asks: (apps, ofOwner) =>
      ofOwner
        ? `Your accounts in ${apps} stay open until an owner says yes: for an owner only an owner's word counts, and none has said that the workspace there is this organization's alone.`
        : `Your accounts in ${apps} stay open until somebody says yes: nobody has said that the workspace there is this organization's alone.`,
    roles: (roles) => `Your role ${roles} in Hallkeep.`,
    keys: (agents) => `Keys that you made stop working: those of ${agents}.`,
    requests: (n, agents) => them.once.requests(n, agents),
    invitations: (n) =>
      n === 1
        ? "1 invitation you sent stops working until somebody sends it again."
        : `${n} invitations you sent stop working until somebody sends them again.`,
    stays:
      "The audit log and what you made inside apps stay. You come back only by invitation, with nothing but what it gives.",
  },
  hand: {
    title: "Left for somebody else",
    accounts:
      "Somebody has to remove your accounts inside apps. Where you have an app through another organization too, it is the same account. Say so before it is removed. An app's own session goes on until it ends it, and for up to five minutes one that checks tokens by itself may accept you.",
    keys: (agents) => `Somebody has to make new keys for what runs with those of ${agents}.`,
    logins: (logins) =>
      `Somebody has to look at what you put into ${logins}: it may still be in your hands.`,
    loginsUnknown: (logins) =>
      `Somebody has to find out whose server ${logins} leads to: Hallkeep does not know who chose it.`,
    files: (files) =>
      `Somebody has to take you out of ${files}: its next plan is refused while it names you.`,
    planned: (files) =>
      `Somebody has to take you out of ${files} before a text that names you is applied.`,
    unknown: (files) =>
      `Somebody has to look in ${files} for you: Hallkeep does not know who is named there.`,
  },
  ask: () => "End your membership now?",
  yes: () => "Yes, end my membership",
  askOn: () => "Set a date on which your membership ends?",
  endsThen: "What ends then",
  today: "This is what you have today. What you get until then ends too.",
  until:
    "Until then nothing of yours changes. The end begins then, and takes longer where many leave at one moment.",
  sees: () => "",
};

export const words = {
  kind: "Leaving",
  when: "When",
  now: "Now",
  on: "On a date",
  day: "Date",
  clock: "Time",
  noDay: "Choose the day.",
  noClock: "Choose the time.",
  zone: (zone: string) => `In your time zone, ${zone}.`,
  set: "Set the date",
  setting: "Setting it…",
  roles: { owner: "an owner", admin: "an admin", helper: "a helper", auditor: "an auditor" },
  them,
  you,
  /** The one line that says how much ends: "Ends at once: their membership, 3 apps, 1 group". */
  summary: (
    first: string,
    of: { apps: number; groups: number; roles: number; keys: number; invitations: number },
    later = false,
  ) => {
    const parts = [
      first,
      of.apps === 0 ? undefined : count(of.apps, "app", "apps"),
      of.groups === 0 ? undefined : count(of.groups, "group", "groups"),
      of.roles === 0 ? undefined : count(of.roles, "role", "roles"),
      of.keys === 0 ? undefined : count(of.keys, "key", "keys"),
      of.invitations === 0 ? undefined : count(of.invitations, "invitation", "invitations"),
    ];
    const when = later ? "Ends then" : "Ends at once";
    return `${when}: ${parts.filter((part) => part !== undefined).join(", ")}`;
  },
  self: "You lose this console and these apps at once, and only an admin who is still here can invite you back.",
  above: "Only someone with their role or a higher one can end their membership.",
  busy: "Ending it…",
  no: "No, not yet",
  gone: (when: string) => `They left already, ${when}.`,
  report: "See what is left to do",
  kept: "I have kept it, go on",
} as const;
