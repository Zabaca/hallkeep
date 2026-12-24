import { useSyncExternalStore } from "react";

const listeners = new Set<() => void>();

/** Tells everyone who reads the address that it was changed from here. */
export const tellAddress = (): void => {
  for (const listener of listeners) listener();
};

export const subscribeAddress = (listener: () => void): (() => void) => {
  listeners.add(listener);
  window.addEventListener("popstate", listener);
  return () => {
    listeners.delete(listener);
    window.removeEventListener("popstate", listener);
  };
};

/** Goes to another page of the console without loading it again. */
export const navigate = (to: string): void => {
  const here = new URL(window.location.href);
  const there = new URL(to, here);
  if (there.href === here.href) return;
  window.history.pushState(null, "", there);
  tellAddress();
  if (there.pathname !== here.pathname) window.scrollTo(0, 0);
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
