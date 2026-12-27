/*
 * What the log is looked through by. It stands in the address, so that it can be sent to someone,
 * and it survives a reload.
 */

export interface Filters {
  /** `person.<id>` or `agent.<id>`: who did it. */
  who?: string | undefined;
  /** `person.<id>`, `group.<id>` or `app.<id>`: what an entry names. */
  about?: string | undefined;
  kind?: string | undefined;
  /** Days, as `2027-01-10`, in the reader's own time. */
  from?: string | undefined;
  to?: string | undefined;
}

const NAMES = { who: "who", about: "about", kind: "what", from: "from", to: "to" } as const;

export const filtersIn = (search: string): Filters => {
  const at = new URLSearchParams(search);
  const found: Filters = {};
  for (const [key, name] of Object.entries(NAMES)) {
    const value = at.get(name);
    if (value !== null && value !== "") found[key as keyof Filters] = value;
  }
  return found;
};

/** The address with this one thing changed, and all else in it left. */
export const withFilter = (href: string, key: keyof Filters, value: string | undefined): string => {
  const url = new URL(href);
  if (value === undefined || value === "") url.searchParams.delete(NAMES[key]);
  else url.searchParams.set(NAMES[key], value);
  return url.toString();
};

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
    ...(about === undefined ? {} : { about: [idOf(about)] }),
    ...(kind === undefined ? {} : { kind }),
    ...(since === undefined ? {} : { from: since }),
    ...(before === undefined ? {} : { until: before }),
  };
};
