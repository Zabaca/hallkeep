import { useSyncExternalStore } from "react";
import { isHeld, unlessHeld } from "./holding.ts";

const listeners = new Set<() => void>();

/** Where the page is, to come back to when it is held and the browser went elsewhere already. */
let at: { href: string; state: unknown } | undefined;
const remember = () => {
  at = { href: window.location.href, state: window.history.state };
};

/** Tells everyone who reads the address that it was changed from here. */
export const tellAddress = (): void => {
  remember();
  for (const listener of listeners) listener();
};

/** The browser's back or forward. It cannot be kept from going, so a page that is held comes back. */
const wentElsewhere = (): void => {
  const same = at !== undefined && at.href.split("#")[0] === window.location.href.split("#")[0];
  if (at !== undefined && !same && isHeld()) {
    window.history.pushState(at.state, "", at.href);
    unlessHeld(() => window.history.back());
    return;
  }
  tellAddress();
};

export const subscribeAddress = (listener: () => void): (() => void) => {
  if (listeners.size === 0) {
    remember();
    window.addEventListener("popstate", wentElsewhere);
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener("popstate", wentElsewhere);
  };
};

/** Goes to another page of the console without loading it again. */
export const navigate = (to: string): void => {
  const here = new URL(window.location.href);
  const there = new URL(to, here);
  if (there.href === here.href) return;
  unlessHeld(() => {
    window.history.pushState(null, "", there);
    tellAddress();
    if (there.pathname !== here.pathname) window.scrollTo(0, 0);
  });
};

/** For a link that a part of the kit follows itself, such as one in a menu. */
export const goTo = (to: string): void => {
  const here = window.location.href;
  const plain = {
    button: 0,
    metaKey: false,
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
    defaultPrevented: false,
  };
  const link = { href: new URL(to, here).href, target: "", download: false };
  if (staysHere(plain, link, here)) navigate(to);
  else window.location.assign(to);
};

/** The address becomes another one, and back does not lead to the one before. */
export const replaceAddress = (to: string): void => {
  window.history.replaceState(window.history.state, "", to);
  tellAddress();
};

export const usePath = (): string =>
  useSyncExternalStore(subscribeAddress, () => window.location.pathname);

/**
 * Whether a click on a link is ours to follow. A new tab, a download and everything outside the
 * console stay the browser's.
 */
export const staysHere = (
  event: Pick<
    MouseEvent,
    "button" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey" | "defaultPrevented"
  >,
  link: { href: string; target: string; download: boolean },
  here: string,
): boolean => {
  if (event.defaultPrevented || event.button !== 0) return false;
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return false;
  if (link.download || (link.target !== "" && link.target !== "_self")) return false;
  const there = new URL(link.href, here);
  if (there.origin !== new URL(here).origin) return false;
  if (!/^\/console(\/|$)/.test(there.pathname) || there.pathname.startsWith("/console/_")) {
    return false;
  }
  // A place on this same page, such as the skip link's.
  return there.hash === "" || there.pathname !== new URL(here).pathname;
};

/** Follows the links to pages of the console, wherever they are. */
export const followLinks = (): (() => void) => {
  const follow = (event: MouseEvent) => {
    const at = event.target instanceof Element ? event.target.closest("a") : null;
    if (at === null || !at.hasAttribute("href")) return;
    const link = { href: at.href, target: at.target, download: at.hasAttribute("download") };
    if (!staysHere(event, link, window.location.href)) return;
    event.preventDefault();
    navigate(at.href);
  };
  document.addEventListener("click", follow);
  return () => document.removeEventListener("click", follow);
};
