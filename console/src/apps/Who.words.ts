const people = (n: number) => (n === 1 ? "1 person" : `${n} people`);

export const words = {
  title: "Who can use it",
  count: (n: number, more: boolean) => `${more ? "More than " : ""}${people(n)}`,
  nobody: {
    title: (app: string) => `Nobody can use ${app} yet`,
    detail: "Not even you. Choose who may.",
  },
  onlyYou: "Only you, so far.",
  all: (n: number, more: boolean) => (more ? "See who that is" : `See all ${people(n)}`),
  everyone: "Everyone who can use it",
  through: (ways: string) => `through ${ways}`,
  directly: "by themselves",
  and: " and ",
  label: "Who can use it",
  roles: "roles",
  as: (role: string) => `as ${role}`,
  whoAs: (who: string, role: string) => `${who} as ${role}`,
  take: "Take access away",
  takeFrom: (who: string) => `Take access away from ${who}`,
  taking: "Taking away…",
  find: "Let someone in",
  findHelp: "Type the name of a person or a group.",
  offered: "People and groups who could be let in",
  give: "Let in",
  giveAs: (role: string) => `Let in as ${role}`,
  giving: "Letting in…",
  notGiven: (who: string, what: string) => `${who} was not let in: ${what}`,
  me: "You",
  noMatch: "No person or group here is called that.",
  already: "They can use it already.",
  alreadyAs: (role: string) => `They have it as ${role} already.`,
  others: "There are others. Type more of the name.",
  lacking: {
    // Only those of this organization are counted, also for an app that others use.
    title: (n: number, app: string) =>
      `${people(n)} in this organization who can use it ${n === 1 ? "lacks" : "lack"} a first or a last name, which ${app} needs`,
    detail: "They are let in all the same. Open each one to write them.",
    label: "Who lacks a first or a last name",
    more: (n: number) => `And ${n} more.`,
    notLookedUp:
      "Who lacks a first or a last name could not be looked up. Load the page again to see.",
  },
} as const;
