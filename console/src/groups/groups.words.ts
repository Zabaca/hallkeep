const people = (n: number) => (n === 1 ? "1 person" : `${n} people`);

export const words = {
  title: "Groups",
  kind: "Group",
  /** The page's title says how many there are, once all of them were read. */
  count: (n: number) => (n === 1 ? "1 group" : `${n} groups`),
  add: "Add a group",
  empty: {
    title: "No groups yet",
    detail: "A group gives several people the same apps at once.",
  },
  adding: {
    title: "A new group",
    detail: "It begins with nobody in it and no apps.",
    otherWords: "new create team",
    submit: "Add the group",
    busy: "Adding…",
    form: "The new group",
    name: "What people call it",
    short: "Short name",
    shortHelp: "For commands and files: small letters, digits and hyphens.",
  },
  members: {
    title: (n: number | undefined, more: boolean) =>
      n === undefined ? "Who is in it" : `${more ? "More than " : ""}${people(n)} in it`,
    label: "Who is in it",
    none: "Nobody is in it yet",
    remove: "Take out",
    removing: "Taking out…",
    find: "Put someone in",
    findHelp: "Type a part of their name or address.",
    found: "People who could be put in",
    nobody: "Nobody here is called that.",
    others: "There are others. Type more of the name.",
    already: "Already in it",
    put: "Put in",
    putting: "Putting in…",
  },
  apps: {
    title: "What it opens",
    none: "It opens nothing yet",
    as: (role: string) => `as ${role}`,
  },
  lately: "What happened lately",
  remove: {
    trigger: "Remove this group",
    title: (group: string) => `Remove ${group}?`,
    members: (n: number, more: boolean) =>
      `${more ? "More than " : ""}${people(n)} ${n === 1 && !more ? "is" : "are"} no longer in it.`,
    apps: (apps: string) => `They can no longer open ${apps}, unless they have it some other way.`,
    group: "The group itself, which cannot be brought back.",
    yes: (group: string) => `Yes, remove ${group}`,
    busy: "Removing…",
    no: (group: string) => `Keep ${group}`,
  },
} as const;
