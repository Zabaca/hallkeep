const number = (n: number) => n.toLocaleString("en-GB");
const people = (n: number) => (n === 1 ? "1 person" : `${number(n)} people`);

export const words = {
  title: "People",
  count: people,
  countWithLeft: (n: number) => `${people(n)}, with those who left`,
  found: (n: number) => `${people(n)} found`,
  add: "Add someone",
  several: "Several are leaving",
  find: "Find by name or address",
  alone: "So far it is only you. Add your colleagues: one form, as many addresses as you like.",
  waiting: (n: number) =>
    n === 1 ? "1 invitation is still open." : `${number(n)} invitations are still open.`,
  notCome: (n: number) =>
    `${people(n)} brought from another login ${n === 1 ? "has" : "have"} not come yet.`,
  seeNotCome: "See who",
  invited: {
    title: "Invited, not joined yet",
    open: "Not joined yet",
    suspended: "Link does not work",
    notSent: "Letter not sent",
    expired: "Link ran out",
    all: (n: number) => `Show all ${n} invitations`,
    fewer: "Show fewer",
  },
  empty: { title: "Nobody here yet" },
  nobody: {
    title: "Nobody is called that",
    detail: "Every word has to be somewhere in the name or the address.",
  },
  you: "You",
  left: "Left",
  leftToday: "Left today",
  leaves: (day: string) => `Leaves ${day}`,
  wasToLeave: (day: string) => `Was to leave ${day}`,
  withLeft: "Also show who has left",
  member: "Member",
} as const;
