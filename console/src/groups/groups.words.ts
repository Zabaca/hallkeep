const people = (n: number) => (n === 1 ? "1 person" : `${n.toLocaleString("en-GB")} people`);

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
    /** Before the group that has the short name that was asked for. */
    there: "It is here:",
    shortHelp: "For commands and files: small letters, digits and hyphens.",
  },
  members: {
    title: (n: number | undefined) => (n === undefined ? "Who is in it" : `${people(n)} in it`),
    label: "Who is in it",
    none: "Nobody is in it yet",
    removeSaid: (name: string) => `Take out ${name}`,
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
    notPut: (who: string, what: string) => `${who} was not put in: ${what}`,
  },
  apps: {
    title: "What it opens",
    none: "It opens nothing yet",
    as: (role: string) => `as ${role}`,
  },
  lately: "What happened lately",
  byFile: (file: string) =>
    `The configuration file ${file} manages this group. Applying it again may undo a change made here.`,
  coming: { title: "Invited, and joining this group" },
  settings: {
    form: "Its names",
    title: "What people call it",
    short: "Short name",
    shortHelp:
      "Apps that read groups are told this from the next sign-in on. Files and commands that use the old one no longer find it.",
    outside: "Outside id",
    outsideHelp: "What another system calls it, when that system says who is in it.",
    none: "None",
    save: "Save",
    busy: "Saving…",
    copy: (name: string) => `hallkeep group show ${name}`,
  },
  search: "Find a group",
  nobody: "No group is called that",
  remove: {
    trigger: "Remove this group",
    title: (group: string) => `Remove ${group}?`,
    members: (names: readonly string[], n: number) => {
      const rest = n - names.length;
      const who =
        rest > 0
          ? `${names.join(", ")} and ${rest.toLocaleString("en-GB")} more`
          : names.length < 2
            ? names.join("")
            : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
      return `${people(n)} ${n === 1 ? "is" : "are"} no longer in it: ${who}.`;
    },
    apps: (apps: string, more: boolean) =>
      `They can no longer open ${apps}${more ? ", nor others not named here" : ""}, unless they have it some other way.`,
    invitations: (n: number) =>
      n === 1
        ? "1 open invitation includes it: whoever joins by it is not put in it."
        : `${n} open invitations include it: whoever joins by one is not put in it.`,
    unread: "Hallkeep could not read which open invitations include it.",
    notAll: "There are more open invitations than were read, and some may include it.",
    group: "The group itself, which cannot be brought back.",
    yes: (group: string) => `Yes, remove ${group}`,
    busy: "Removing…",
    no: (group: string) => `Keep ${group}`,
  },
  told: {
    group_added: "added the group {group}",
    group_removed: "removed the group {group} and the access it had",
    group_member_added: "put {member} in {group}",
    group_member_removed: "took {member} out of {group}",
  },
  fixes: {
    group_not_found: "It may have been removed meanwhile. Look in the list of groups.",
    not_in_group: "There is nothing to take away. Someone may have done it meanwhile.",
  },
} as const;
