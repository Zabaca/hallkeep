import { HallkeepError } from "./errors.ts";

const THIS_MACHINE = new Set(["localhost", "127.0.0.1", "[::1]"]);

/** True for an address that may do without https, as in Hallkeep: one on this machine. */
export function isPlain(url: URL): boolean {
  return url.protocol === "http:" && THIS_MACHINE.has(url.hostname);
}

function read(what: string, address: string): URL {
  let url: URL;
  try {
    url = new URL(address);
  } catch (cause) {
    throw new HallkeepError("settings", `The ${what} is not a whole address. Give one such as https://login.example.com.`, { cause });
  }
  if (url.protocol !== "https:" && !isPlain(url)) {
    throw new HallkeepError("settings", `The ${what} has to begin with https://. Only one on this machine, such as http://localhost:3000, may do without.`);
  }
  if (url.username || url.password || address.includes("?") || address.includes("#")) {
    throw new HallkeepError("settings", `The ${what} may have no name, password, query or fragment in it.`);
  }
  return url;
}

/** The issuer, which is compared letter for letter and so is given back as it was. */
export function issuerAddress(issuer: string): URL {
  return read("issuer", issuer);
}

/** The app's own address, without a path. */
export function appAddress(address: string): URL {
  const url = read("url of the app", address);
  if (url.pathname !== "/") {
    throw new HallkeepError("settings", `The url of the app may have no path. Give ${url.origin}.`);
  }
  return url;
}

/** A path of this app that is set once: one that is none is a mistake, and said when the app starts. */
export function settingPath(what: string, path: string): string {
  const read = returnPath(path);
  if (read === "/" && path !== "/") {
    throw new HallkeepError("settings", `The ${what} has to be a path of this app that begins with a slash, such as /auth.`);
  }
  return read;
}

/** The longest path to come back to, as it is written in the cookie that it goes along in: browsers drop one
 * over 4,096 bytes, and a backslash takes two letters there. */
const LONGEST = 2000;

/**
 * Where to go after signing in: a path of this app, or else its front page. Anything that could lead
 * elsewhere, such as `//other.example.com` or a whole address, is passed over, and so is what is too long to keep.
 */
export function returnPath(sent: string | null): string {
  if (!sent?.startsWith("/")) return "/";
  // Read as a browser reads it, which takes a backslash for a slash and drops tabs and line ends: what
  // then names another site is passed over, and what is left is written anew.
  let at: URL;
  try {
    at = new URL(sent, "https://app.invalid");
  } catch {
    // Such as `//`, which names a site and gives no name.
    return "/";
  }
  // `/.//host` is a path here and becomes `//host`, which a browser reads as another site.
  if (at.origin !== "https://app.invalid" || at.pathname.startsWith("//")) return "/";
  const path = `${at.pathname}${at.search}${at.hash}`;
  return JSON.stringify(path).length - 2 > LONGEST ? "/" : path;
}
