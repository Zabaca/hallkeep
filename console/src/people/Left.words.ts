export const words = {
  left: (when: string) => `They left ${when}.`,
  hand: {
    title: (n: number) => (n === 0 ? "Left to do by hand" : `Left to do by hand (${n})`),
    account: "Remove their account there, if it has one.",
    signed: (when: string) => `They signed in there, last ${when}.`,
    notSigned: "No sign-in of theirs is in the log.",
    open: (app: string) => `Open ${app}`,
    keys: (agents: string) =>
      `Keys that they made, of ${agents}, no longer work. Make new ones for what still needs them.`,
    invitation: (address: string) =>
      `The invitation they sent to ${address} does not work until somebody sends it again.`,
    nothing: "Hallkeep knows of no app that they signed in to.",
    from: (days: number) =>
      `This lists the apps that the log shows them signing in to. The log is kept ${days} days, and Hallkeep cannot see accounts inside apps: also look in any app they may have been given another way.`,
    fromNow:
      "This lists what they could open and what the log shows them signing in to. Hallkeep cannot see accounts inside apps: also look in any app they may have been given another way.",
    noLog:
      "Hallkeep could not read which apps they signed in to, so look in every app for their account.",
  },
  notice: {
    title: "What the apps notice",
    soon: (until: string) =>
      `An app that checks tokens by itself may go on accepting them until ${until}, five minutes after they left.`,
    past: "The five minutes in which a token could still be accepted have passed.",
    front: "Its proxy asks Hallkeep about every request, so it turns them away at the next one.",
    told: "Hallkeep tells it that they are out. If it does not act on that, a session of its own goes on.",
    notTold:
      "It is not told. A session of its own inside the app goes on until the app ends it, and Hallkeep cannot see or end it.",
    untold: (why: string) => `Hallkeep could not tell it that sign-ins had ended: ${why}`,
    gone: "It is not among the apps here now, so Hallkeep cannot say what it notices.",
    unread: "Hallkeep could not read how this app learns of it.",
    none: "Hallkeep knows of no app that they signed in to.",
  },
  ended: {
    title: "What ended",
    membership: (organization: string) => `Their membership of ${organization}.`,
    signIns: "Their sign-ins to apps, with what renews them.",
    groups: (groups: string) => `Their place in ${groups}.`,
    apps: (n: number, apps: string) => `Their access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made, of ${agents}.`,
    access: "Their groups, roles and access to apps.",
  },
  back: {
    title: "Coming back",
    how: "They come back by invitation, and begin with nothing but what it gives.",
    open: "An invitation to them is open.",
    see: "Open the invitation",
    again: "Invite them again",
  },
  lately: "What happened lately",
} as const;
