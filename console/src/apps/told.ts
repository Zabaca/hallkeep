/*
 * What a template said to put into an app that was added on this visit, in the words of that app.
 * Nothing ties an app to its template afterwards, so it is here alone. No secret is kept with it: a
 * value that holds one is kept cut where the secret stood.
 */

import type { Answer } from "../api/client.ts";

type InTheApp = NonNullable<Answer<"post", "/apps">["in_the_app"]>;

export interface Told {
  title: string;
  where: { text: string; address: string | null };
  /** `parts` is what stands around the secret; null when nobody can be shown the value. */
  settings: {
    field: string;
    parts: string[] | null;
    optional: boolean;
    note: string | null;
  }[];
  notes: string[];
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
    return { field, parts, optional, note };
  }),
  notes: told.notes,
  tried: told.tried,
  version: told.version,
});

/** The value as it stands now. None when it holds a secret that is not here. */
export const standing = (parts: string[] | null, secret: string | undefined): string | null => {
  if (parts === null) return null;
  if (parts.length === 1) return parts[0] ?? null;
  return secret === undefined ? null : parts.join(secret);
};

export const keepTold = (app: string, told: Told): void =>
  sessionStorage.setItem(nameOf(app), JSON.stringify(told));

export const toldOf = (app: string): Told | undefined => {
  const kept = sessionStorage.getItem(nameOf(app));
  return kept === null ? undefined : (JSON.parse(kept) as Told);
};
