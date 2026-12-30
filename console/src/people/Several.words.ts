const people = (n: number) => (n === 1 ? "1 person" : `${n} people`);
const memberships = (n: number) => (n === 1 ? "1 membership" : `${n} memberships`);

export const words = {
  kind: "Leaving",
  title: "Several are leaving",
  intro: (most: number) =>
    `All of them leave, or none does. You see what ends for each before anything happens. At most ${most} at once.`,
  find: "Find by name or address",
  listed: "People to tick",
  above: "Only someone with their role or a higher one can end their membership.",
  nobody: "Nobody is called that.",
  more: "Show more people",
  ticked: (n: number, names: string) => `${people(n)} ticked: ${names}.`,
  paste: "Or paste addresses",
  pasteHelp: "One a line, or with commas between them.",
  see: "See what ends",
  seeing: "Looking…",
  none: "Tick somebody, or paste an address.",
  notAddresses: (list: string) => `These are not email addresses: ${list}.`,
  missing: (list: string) => `Nobody who is here has: ${list}.`,
  unclear: (list: string) =>
    `Several people have the same address. Tick the ones you mean: ${list}.`,
  tooMany: (n: number, most: number) =>
    `That is ${people(n)}, and at most ${most} leave at once. Take some out, and end the rest after.`,
  self: "You leave by yourself, not in a list of others. Do that on your own page.",
  refused: {
    title: (n: number) => (n === 1 ? "1 cannot be ended" : `${n} cannot be ended`),
    detail: "Nothing was done with anyone.",
    leaveOut: "Leave them out",
  },
  ends: (n: number) => `What ends when these ${n} leave`,
  endsOne: (name: string) => `What ends when ${name} leaves`,
  back: "Back to who leaves",
  askNow: (n: number) => `End ${memberships(n)} now?`,
  yesNow: (n: number) => `Yes, end ${memberships(n)}`,
  askOn: (n: number) => `Set a date on which ${memberships(n)} end?`,
  set: (n: number) => `Set the date for ${people(n)}`,
  hasDate: (when: string) => `They already leave ${when}. The new date takes its place.`,
  done: {
    out: (n: number) => (n === 1 ? "1 person is out" : `${n} people are out`),
    leave: (n: number, when: string) =>
      n === 1 ? `1 person leaves ${when}` : `${n} people leave ${when}`,
    until: "Until then nothing of theirs changes, and nobody tells them.",
    report: (name: string) => `Open ${name}'s report`,
    page: (name: string) => `Open ${name}`,
    only: (n: number) =>
      `Hallkeep could not write ${n === 1 ? "1 of these reports" : `${n} of these reports`} down. Their page has the only copy, until you close the tab.`,
    left: "What is left to do by hand is in each report.",
  },
} as const;
