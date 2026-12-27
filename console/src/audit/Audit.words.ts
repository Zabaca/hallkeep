import { words as time } from "../lib/time.words.ts";

/** "1 December", with the year when it is not this one. */
export const dayOf = (day: string, now: Date = new Date()): string => {
  const at = new Date(`${day}T00:00:00`);
  if (Number.isNaN(at.getTime())) return day;
  return new Intl.DateTimeFormat(time.locale, {
    day: "numeric",
    month: "long",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  }).format(at);
};

export const words = {
  tab: "Audit log",
  today: (n: number, more: boolean) => {
    if (n === 0) return "Nothing has happened today";
    if (more) return `More than ${n} things happened today`;
    return n === 1 ? "1 thing happened today" : `${n} things happened today`;
  },
  /** "4 changes of the sign-in rules", before who, about whom and when. */
  counted: (n: number, more: boolean, one: string, many: string) => {
    if (n === 0) return `No ${many}`;
    if (more) return `More than ${n} ${many}`;
    return n === 1 ? `1 ${one}` : `${n} ${many}`;
  },
  thing: { one: "thing", many: "things" },
  by: "by",
  about: "about",
  and: "and",
  since: (day: string) => `since ${day}`,
  until: (day: string) => `until ${day}`,
  none: { title: "Nothing has happened yet" },
  nothing: { title: "Nothing in the log matches", clear: "Show everything" },
  open: (when: string) => `${when}, open the entry`,
  export: "Download as a file",
  find: "Find in the log",
  findHelp: "A name, an app, or a word for what happened.",
  found: "What can be looked for",
  nobody: "Nothing here is called that.",
  aboutToo: (app: string) => `, about ${app}`,
  andToo: (app: string) => ` and ${app}`,
  chosen: "Looked for",
  remove: "Remove the filter",
  filter: "Filter",
  filters: {
    what: "What happened",
    anything: "Anything",
    from: "From",
    to: "To",
    person: "Person",
    agent: "Agent",
    group: "Group",
    app: "App",
    kind: "What happened",
    gone: "something that is not here any more",
  },
} as const;
