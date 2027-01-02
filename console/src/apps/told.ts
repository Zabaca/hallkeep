/*
 * What a template said to put into an app that was added on this visit, in the words of that app.
 * Nothing ties an app to its template afterwards, so it is here alone. No secret is kept with it: a
 * value that holds one is kept cut where the secret stood.
 */

import type { Answer } from "../api/client.ts";

type InTheApp = NonNullable<Answer<"post", "/apps">["in_the_app"]>;
type Addressed = Pick<Answer<"get", "/apps/{app}">, "id" | "launch_address"> & {
  oidc: { redirect_addresses: string[] } | null;
  saml: { addresses: { address: string }[] } | null;
};

export interface Told {
  title: string;
  where: { text: string; address: string | null };
  /** `parts` is what stands around the secret; null when nobody can be shown the value. */
  settings: {
    field: string;
    parts: string[] | null;
    /** Whether the value holds the secret, which is why it may not be here. */
    secret: boolean;
    optional: boolean;
    note: string | null;
  }[];
  /** What was to be read before anything is done in the app. */
  first?: string[];
  notes: string[];
  /** What is done in the app once it is added, and no earlier. */
  onceAdded: string | null;
  /** That other apps have its id, as it was said when it was added. `said` once it was said to be another account. */
  sharedId?: { detail: string; said: boolean };
  tried: boolean;
  version: string | null;
}

const nameOf = (app: string) => `hallkeep:told:${app}`;

export const toldFrom = (told: InTheApp, secret: string | null): Told => ({
  title: told.title,
  where: { text: told.where.text, address: told.where.address },
  settings: told.settings.map(({ field, value, optional, note, secret: holds }) => {
    let parts: string[] | null = value === null ? null : [value];
    // One that holds the secret is not kept where it cannot be found in it and cut out.
    if (holds) {
      parts = value === null || secret === null || secret === "" ? null : value.split(secret);
      if (parts?.length === 1) parts = null;
    }
    return { field, parts, secret: holds, optional, note };
  }),
  first: told.first,
  notes: told.notes,
  onceAdded: told.once_added,
  tried: told.tried,
  version: told.version,
});

/** The value as it stands now. None when it holds a secret that is not here. */
export const standing = (parts: string[] | null, secret: string | undefined): string | null => {
  if (parts === null) return null;
  if (parts.length === 1) return parts[0] ?? null;
  return secret === undefined ? null : parts.join(secret);
};

/** What the list was made of. Of an app with other addresses it says what is no longer so. */
const addressesOf = (app: Addressed) => {
  const there = app.saml?.addresses.map((one) => one.address) ?? app.oidc?.redirect_addresses ?? [];
  return JSON.stringify([app.launch_address, [...there].sort()]);
};

export const keepTold = (app: Addressed, told: Told): void =>
  sessionStorage.setItem(nameOf(app.id), JSON.stringify({ of: addressesOf(app), told }));

/** None once an address of the app was changed: its page then shows the settings of any app. */
export const toldOf = (app: Addressed): Told | undefined => {
  const kept = sessionStorage.getItem(nameOf(app.id));
  if (kept === null) return undefined;
  const { of, told } = JSON.parse(kept) as { of: string; told: Told };
  return of === addressesOf(app) ? told : undefined;
};
