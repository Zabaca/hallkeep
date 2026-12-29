export const words = {
  who: "What waits for an answer",
  agentsUnread: "What agents ask for could not be read.",
  accessUnread: "Who asks for access could not be read.",
  asks: "asks for access to",
  notShown: "Nothing here shows that this address is theirs.",
  fromOutside: "They signed up by themselves, and nobody here has let them into an app yet.",
  sameName: (name: string) => `Somebody else here is called ${name} too.`,
  wrote: (why: string) => `They wrote: “${why}”`,
  yes: "Give access",
  giving: "Giving access",
  no: "Say no",
  sayingNo: "Saying no",
  whyNot: "Why not? (optional)",
  theyRead: "They read this on their page, without your name.",
  leave: "Not now",
  noTo: (person: string, app: string) => `Say no to ${person}, who asks for ${app}`,
  opens: (person: string, app: string) => `${person} can open ${app}.`,
  /** Before the yes, on each request: short, since it stands on every one. */
  secondAhead: "With no second step yet, they set one up first.",
  secondStep:
    "A second step is asked for here: whoever has set none up does that first, when they open it.",
  secondReading: "Hallkeep is reading whether a second step is asked for here.",
  secondUnread:
    "Hallkeep could not read whether a second step is asked for here. If it is, whoever has set none up does that first, when they open it.",
  stays: (person: string, app: string) => `${person} is told that ${app} stays closed to them.`,
  all: (more: number) => `Show ${more} more`,
} as const;
