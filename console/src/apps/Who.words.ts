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
  as: (role: string) => `as ${role}`,
  take: "Take access away",
  takeFrom: (who: string) => `Take access away from ${who}`,
  taking: "Taking away…",
  find: "Let someone in",
  findHelp: "Type the name of a person or a group.",
  offered: "People and groups who could be let in",
  give: "Let in",
  giving: "Letting in…",
  me: "You",
  noMatch: "No person or group here is called that.",
  others: "There are others. Type more of the name.",
} as const;
