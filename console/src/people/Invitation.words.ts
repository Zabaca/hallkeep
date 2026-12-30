export const words = {
  kind: "Invitation",
  sent: (address: string, when: string) =>
    `A letter with the link went to ${address} ${when}. That the mail server took it does not say that it arrived.`,
  waiting: (address: string) => `A letter with the link is on its way to ${address}.`,
  notSent: "The letter was not sent.",
  byHand: "No letter was sent. The link is passed on by hand.",
  byAgent: (agent: string) =>
    `The agent ${agent} invited them, and no agent is handed a link. Make one and pass it on.`,
  works: (until: string) => `The link works once, until ${until}.`,
  expired: (when: string) => `The link ran out ${when}.`,
  ended: (when: string) => `It was ended ${when}. Its link does not work.`,
  accepted: (when: string) => `They joined ${when}.`,
  openPerson: "Open their page",
  gets: {
    title: "What they get",
    role: (role: string) => `The role ${role} in Hallkeep.`,
    groups: (groups: readonly string[], list: string) =>
      groups.length === 1 ? `The group ${list}.` : `The groups ${list}.`,
    nothing: "No groups. They can open only what is given to them by name.",
    app: (title: string) => `They can open ${title} once they join.`,
  },
  by: (who: string, when: string) => `Invited by ${who} ${when}.`,
  you: "you",
  someone: "someone",
  newLink: "Make a new link to hand on",
  newLinkHelp: "The link from before stops working, and this invitation becomes yours.",
  making: "Making it…",
  send: "Send it by letter",
  sendAgain: "Send it again",
  sending: "Sending…",
  sendAnew: "Send a new invitation",
  sentNow: (address: string) =>
    `A new letter is on its way to ${address}. The link from before stops working.`,
  openNew: "Open the new invitation",
  passOn:
    "Pass it on to the person it is for, and to nobody else: whoever has it can join with it. The link from before has stopped working.",
  link: "invitation link",
  saved: "You saved the link. It is not shown again.",
  inviteAgain: "Invite them again",
  end: {
    trigger: "End the invitation",
    title: (who: string) => `End the invitation of ${who}?`,
    lost: "Its link stops working.",
    yes: "Yes, end it",
    busy: "Ending…",
    no: "Keep it",
  },
} as const;
