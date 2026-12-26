export const words = {
  kind: "Leaving",
  title: (name: string) => `What ends when ${name} leaves`,
  once: {
    title: "At once",
    membership: (organization: string) => `Their membership of ${organization}.`,
    groups: (n: number, groups: string) =>
      `Their place in ${n === 1 ? groups : `${n} groups: ${groups}`}.`,
    noGroups: "They are in no group.",
    apps: (n: number, apps: string, more: boolean) =>
      n === 1 && !more
        ? `Their access to ${apps}.`
        : `Their access to ${more ? "more than " : ""}${n} apps: ${apps}.`,
    noApps: "They can open no app.",
    signIns: "Their sign-ins to apps, with what renews them.",
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made stop working: those of ${agents}.`,
    invitations: (n: number) =>
      n === 1
        ? "1 invitation they sent stops working until somebody sends it again."
        : `${n} invitations they sent stop working until somebody sends them again.`,
    unread: (what: string) => `Hallkeep could not read ${what} just now.`,
    theirApps: "which apps they can open",
    theKeys: "which keys they made",
    theInvitations: "which invitations they sent",
  },
  within: {
    title: "Within five minutes",
    detail:
      "An app that checks tokens by itself may go on accepting them for up to five minutes. A session that an app keeps of its own goes on until the app ends it, and Hallkeep cannot see that.",
  },
  hand: {
    title: "Left for you afterwards",
    detail:
      "Hallkeep cannot remove accounts inside apps. The report after this lists the apps to look in.",
  },
  stays: {
    title: "What stays",
    detail:
      "The audit log, and whatever they made inside apps. They come back by invitation, with nothing but what it gives.",
  },
  owner:
    "An organization always has an owner. If they are the only one who can get in, this is refused: make somebody else an owner first.",
  self: "This is you. You lose this console and these apps at once, and only an admin who is still here can invite you back.",
  ask: (name: string) => `End ${name}'s membership now?`,
  yes: (name: string) => `Yes, end ${name}'s membership`,
  busy: "Ending it…",
  no: "No, not yet",
  gone: (when: string) => `They left already, ${when}.`,
  report: "See what is left to do",
} as const;
