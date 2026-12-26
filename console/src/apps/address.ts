/*
 * What somebody types for "the app's address", and what is made of it. They may paste the page that
 * they use, or the redirect address from the app's settings, with or without "https://".
 */

const onThisMachine = /^(localhost|127(\.\d+){3}|\[::1\]|[a-z0-9.-]+\.localhost)$/i;

/** A whole address: https unless it says otherwise, and http for this machine. */
export const withScheme = (typed: string): string => {
  const text = typed.trim();
  if (text === "" || /^[a-z][a-z0-9+.-]*:\/\//i.test(text)) return text;
  const host = /^(\[[^\]]*\]|[^/:?#]*)/.exec(text)?.[0] ?? "";
  return `${onThisMachine.test(host) ? "http" : "https"}://${text}`;
};

const parsed = (address: string): URL | undefined => {
  try {
    return new URL(address);
  } catch {
    return undefined;
  }
};

/** Words that stand in the path of a page that people come back to from signing in. */
const comesBack = /(callback|oauth|oidc|openid|redirect|sso|sign-?in|log-?in|auth)/i;

/** Where the page of apps leads: what was typed, unless that is the page to come back to. */
export const launchOf = (address: string): string => {
  const url = parsed(address);
  if (url === undefined || !comesBack.test(url.pathname)) return address;
  return `${url.origin}/`;
};

/** The host as a front check takes it: without the scheme, with a port that is not the usual one. */
export const hostOf = (typed: string): string => parsed(withScheme(typed))?.host ?? typed.trim();

/** Scheme, host and port. Nothing when it is no address. */
export const placeOf = (address: string): string | undefined => {
  const origin = parsed(address)?.origin;
  return origin === "null" ? undefined : origin;
};

/**
 * The addresses of `wanted` that are not there yet, when each is at a place that the app has
 * already. Nothing when one of them is elsewhere: that is not added with one press.
 */
export const addedAtSamePlace = (
  there: readonly string[],
  wanted: readonly string[],
): string[] | undefined => {
  const places = new Set(there.map(placeOf));
  const added = wanted.filter((one) => !there.includes(one));
  const all = added.every((one) => placeOf(one) !== undefined && places.has(placeOf(one)));
  return all && added.length > 0 ? added : undefined;
};
