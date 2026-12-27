export const words = {
  who: "Who waits for access",
  asks: "asks for access to",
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
  secondStep:
    "A second step is asked for here: whoever has set none up does that first, when they open it.",
  stays: (person: string, app: string) => `${person} is told that ${app} stays closed to them.`,
  all: (more: number) => `Show ${more} more`,
} as const;
