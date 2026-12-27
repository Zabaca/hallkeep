/*
 * What the log is looked through by. It stands in the address, so that it can be sent to someone,
 * and it survives a reload.
 */

export interface Filters {
  /** `person.<id>` or `agent.<id>`: who did it. */
  who?: string | undefined;
  /** `person.<id>`, `group.<id>` or `app.<id>`: what an entry names. Two, when it names both. */
  about?: readonly string[] | undefined;
  kind?: string | undefined;
  /** Days, as `2027-01-10`, in the reader's own time. */
  from?: string | undefined;
  to?: string | undefined;
}

const NAMES = { who: "who", about: "about", kind: "what", from: "from", to: "to" } as const;

/** As many things as the API takes an entry to name at once. */
const MOST_ABOUT = 2;

export const filtersIn = (search: string): Filters => {
  const at = new URLSearchParams(search);
  const found: Filters = {};
  for (const key of ["who", "kind", "from", "to"] as const) {
    const value = at.get(NAMES[key]);
    if (value !== null && value !== "") found[key] = value;
  }
  const about = at.getAll(NAMES.about).filter((one) => one !== "");
  if (about.length > 0) found.about = about.slice(0, MOST_ABOUT);
  return found;
};

/** The address with this one thing changed, and all else in it left. */
export const withFilter = <K extends keyof Filters>(
  href: string,
  key: K,
  value: Filters[K],
): string => {
  const url = new URL(href);
  url.searchParams.delete(NAMES[key]);
  for (const one of [value ?? []].flat()) {
    if (one !== "") url.searchParams.append(NAMES[key], one);
  }
  return url.toString();
};

/** The first part of `app.<id>`. */
const sortOf = (chosen: string) => chosen.slice(0, chosen.indexOf("."));

/**
 * What is looked for with one more thing to be named. It takes the place of one of its own sort,
 * since an entry that names an app and another app is not what anybody is after.
 */
export const andAbout = (about: readonly string[] = [], one: string): string[] =>
  [...about.filter((old) => sortOf(old) !== sortOf(one)), one].slice(-MOST_ABOUT);

const idOf = (chosen: string) => chosen.slice(chosen.indexOf(".") + 1);

/** The start of a day, or of the day after it, as the API takes a moment. */
const dayStart = (day: string, later = 0): string | undefined => {
  const at = new Date(`${day}T00:00:00`);
  if (Number.isNaN(at.getTime())) return undefined;
  at.setDate(at.getDate() + later);
  return at.toISOString();
};

/** The same, as the API's list and export take it. */
export const queryOf = ({ who, about, kind, from, to }: Filters) => {
  const since = from === undefined ? undefined : dayStart(from);
  // The day that is named is in it, to its end.
  const before = to === undefined ? undefined : dayStart(to, 1);
  return {
    ...(who === undefined ? {} : { actor: idOf(who) }),
    ...(about === undefined ? {} : { about: about.map(idOf) }),
    ...(kind === undefined ? {} : { kind }),
    ...(since === undefined ? {} : { from: since }),
    ...(before === undefined ? {} : { until: before }),
  };
};
