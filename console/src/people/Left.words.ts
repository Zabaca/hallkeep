/** What could not be read, by the API's word for the part. */
const parts: Record<string, string> = {
  apps_opened: "which apps they signed in to",
  access: "what they could open",
  sign_ins: "which sign-ins ended",
  keys: "which keys stop",
  invitations: "which invitations they sent",
  files: "which files name them",
};

export const words = {
  out: (name: string) => `${name} is out`,
  noMore: (organization: string) =>
    `They can no longer sign in with Hallkeep to anything at ${organization}.`,
  ended: (when: string, by: string | undefined) =>
    by === undefined ? `Ended ${when}.` : `Ended ${when} by ${by}.`,
  you: "you",
  operator: "whoever runs Hallkeep",
  parts,
  part: "a part of this",
  unread: (what: string) => `Hallkeep could not read ${what} in time, so there may be more.`,
  hand: {
    title: "Left to do by hand",
    signed: (when: string) => `They last signed in ${when}.`,
    signedUnread: "Hallkeep could not read whether they signed in to it.",
    remove: "Remove their account there.",
    removeIf: "Remove their account there, if it has one.",
    /** For a word about their account that this page does not know. */
    look: "Look there.",
    open: (app: string) => `Open ${app}`,
    none: "No sign-in of theirs to an app is known.",
    noneUnread: "Hallkeep could not read whether there is an app left to see to.",
    unused: (n: number, more: boolean, since: string) => {
      const apps = more ? `${n} more` : n === 1 ? "1 app" : `${n} apps`;
      return `${apps} that they could open. No sign-in of theirs is in the log since ${since}.`;
    },
    keys: (agents: string) =>
      `Keys that they made, of ${agents}, no longer work. Make new ones for what still needs them.`,
    invitation: (address: string) =>
      `The invitation they sent to ${address} does not work until somebody sends it again.`,
    file: (file: string) =>
      `${file} still names them: its next plan is refused as a whole until they are taken out of it.`,
    see: "Open the invitation",
  },
  notice: {
    front: "Its proxy turns them away at the next request.",
    ended: "It does not listen for sign-outs: its own session goes on until it ends it.",
    telling: "Hallkeep is still telling it that they are out.",
    last: (why: string) => `The last try: ${why}`,
    told: (when: string) =>
      `Hallkeep told it ${when} that they are out. If it does not act on that, its own session goes on.`,
    notTold: (why: string | null) =>
      `Hallkeep could not tell it that they are out, and has given up${why === null ? "." : `: ${why}`} Its own session goes on until it ends it.`,
    unknown: "Look there for whether it knows.",
    unread: "Hallkeep could not read whether it was told that they are out.",
    gone: "It is not among the apps here any more.",
    hereUnread: "Hallkeep could not read whether it is still among the apps here.",
  },
  until: (time: string) =>
    `Until ${time} an app that checks tokens by itself may still accept them.`,
  unseen: "Hallkeep cannot see accounts inside apps.",
  ownPassword:
    "An app with a password of its own may still let them in until their account there is removed.",
  kept: (until: string) => `This report can be opened until ${until}.`,
  what: {
    title: "What ended",
    membership: (organization: string) => `Their membership of ${organization}.`,
    signIns: "Their sign-ins to apps, with what renews them.",
    groups: (groups: string) => `Their place in ${groups}.`,
    apps: (n: number, apps: string) => `Their access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made, of ${agents}.`,
  },
  open: "An invitation to them is open.",
  again: "Invite them again",
} as const;
