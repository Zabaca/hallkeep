const count = (n: number, one: string, many: string) => (n === 1 ? `1 ${one}` : `${n} ${many}`);

export const words = {
  kind: "Leaving",
  title: (name: string) => `What ends when ${name} leaves`,
  /** The one line that says how much ends: "At once: 3 apps, 1 group". */
  summary: (of: {
    apps: number | undefined;
    more: boolean;
    groups: number;
    roles: number;
    keys: number;
    invitations: number;
  }) => {
    const parts = [
      "their membership",
      of.apps === undefined || of.apps === 0
        ? undefined
        : `${of.more ? "more than " : ""}${count(of.apps, "app", "apps")}`,
      of.groups === 0 ? undefined : count(of.groups, "group", "groups"),
      of.roles === 0 ? undefined : count(of.roles, "role", "roles"),
      of.keys === 0 ? undefined : count(of.keys, "agent's key", "agents' keys"),
      of.invitations === 0 ? undefined : count(of.invitations, "invitation", "invitations"),
    ];
    return `Ends at once: ${parts.filter((part) => part !== undefined).join(", ")}`;
  },
  once: {
    title: "What ends at once",
    membership: (organization: string) => `Their membership of ${organization}.`,
    groups: (n: number, groups: string) =>
      `Their place in ${n === 1 ? groups : `${n} groups: ${groups}`}.`,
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
    stays:
      "The audit log and what they made inside apps stay. They come back only by invitation, with nothing but what it gives.",
    unread: (what: string) => `Hallkeep could not read ${what} just now.`,
    theirApps: "which apps they can open",
    theKeys: "which keys they made",
    theInvitations: "which invitations they sent",
  },
  hand: {
    title: "Left for you",
    accounts:
      "Removing their accounts inside apps: the report lists them. An app's own session goes on until it ends it, and for up to five minutes one that checks tokens by itself may accept them.",
    keys: (agents: string) => `Making new keys for what runs with those of ${agents}.`,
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
