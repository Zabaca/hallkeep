export const words = {
  out: (name: string) => `${name} is out`,
  noMore: (organization: string) =>
    `They can no longer sign in with Hallkeep to anything at ${organization}.`,
  ended: (when: string, by: string | undefined) =>
    by === undefined ? `Ended ${when}.` : `Ended ${when} by ${by}.`,
  you: "you",
  operator: "whoever runs Hallkeep",
  hand: {
    title: "Left to do by hand",
    signed: (when: string) => `They last signed in ${when}.`,
    remove: "Remove their account there.",
    removeIf: "Remove their account there, if it has one.",
    open: (app: string) => `Open ${app}`,
    none: "No sign-in of theirs to an app is in the log.",
    noLog:
      "Hallkeep could not read whether they signed in to these, so look in each for their account.",
    unused: (n: number, more: boolean) => {
      const apps = `${n} ${more ? "more " : ""}${n === 1 && !more ? "app" : ""}`.trim();
      return `${apps} that they could open. No sign-in of theirs is in the log.`;
    },
    keys: (agents: string) =>
      `Keys that they made, of ${agents}, no longer work. Make new ones for what still needs them.`,
    invitation: (address: string) =>
      `The invitation they sent to ${address} does not work until somebody sends it again.`,
    see: "Open the invitation",
  },
  notice: {
    front: "Its proxy turns them away at the next request.",
    told: "Hallkeep tells it that they are out. If it does not act on that, its own session goes on.",
    notTold: "Its own session goes on until it ends it.",
    untold: (why: string) => `Hallkeep could not tell it that they are out: ${why}`,
    gone: "It is not among the apps here now.",
    unread: "Hallkeep could not read how it learns of this.",
  },
  until: (time: string) =>
    `Until ${time} an app that checks tokens by itself may still accept them.`,
  unseen: "Hallkeep cannot see accounts inside apps.",
  ownPassword:
    "An app with a password of its own may still let them in until their account there is removed.",
  kept: (days: number) =>
    `The log is kept ${days} days, and a sign-in from before that does not show.`,
  what: {
    title: "What ended",
    membership: (organization: string) => `Their membership of ${organization}.`,
    signIns: "Their sign-ins to apps, with what renews them.",
    groups: (groups: string) => `Their place in ${groups}.`,
    apps: (n: number, apps: string) => `Their access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made, of ${agents}.`,
    access: "Their groups, roles and access to apps.",
    lately: "From the log",
  },
  open: "An invitation to them is open.",
  again: "Invite them again",
} as const;
