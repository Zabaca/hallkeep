/*
 * The secrets that were just made, until whoever made them has copied them. In memory alone: in no
 * storage, gone with the page.
 */

const secrets = new Map<string, string>();

/** An app's client secret, or the key of its proxy. */
export type Made = "secret" | "key";

export const keep = (app: string, what: Made, value: string | null | undefined): void => {
  if (value !== null && value !== undefined) secrets.set(`${what}:${app}`, value);
};

export const kept = (app: string, what: Made): string | undefined => secrets.get(`${what}:${app}`);

export const forget = (app: string, what: Made): void => {
  secrets.delete(`${what}:${app}`);
};
