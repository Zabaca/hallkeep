import { useCallback, useSyncExternalStore } from "react";
import { subscribeAddress, tellAddress } from "../lib/address-bar.ts";
import { unlessHeld } from "../lib/holding.ts";

/** Set on the history entry that opening added, so that closing knows it can go back. */
const pushed = "hallkeepOpened";

/** Going back takes a moment, and asking again meanwhile must not go back twice. */
let closing = false;

/**
 * Which thing is open, kept in the address: the browser's back closes it, and a link opens
 * it. Choosing another while one is open replaces it, so that back returns to the list.
 */
export const useOpen = (param = "open") => {
  const open = useSyncExternalStore(
    subscribeAddress,
    () => new URLSearchParams(window.location.search).get(param) ?? undefined,
  );

  const show = useCallback(
    (id: string) => {
      const url = new URL(window.location.href);
      const already = url.searchParams.get(param);
      if (already === id) return;
      url.searchParams.set(param, id);
      unlessHeld(() => {
        if (already === null) window.history.pushState({ [pushed]: true }, "", url);
        else window.history.replaceState(window.history.state, "", url);
        tellAddress();
      });
    },
    [param],
  );

  const closeNow = useCallback(() => {
    const state = window.history.state as Record<string, unknown> | null;
    if (state?.[pushed] === true) {
      if (closing) return;
      closing = true;
      window.addEventListener("popstate", () => (closing = false), { once: true });
      window.history.back();
      return;
    }
    const url = new URL(window.location.href);
    url.searchParams.delete(param);
    window.history.replaceState(null, "", url);
    tellAddress();
  }, [param]);

  const close = useCallback(() => unlessHeld(closeNow), [closeNow]);

  return { open, show, close };
};
