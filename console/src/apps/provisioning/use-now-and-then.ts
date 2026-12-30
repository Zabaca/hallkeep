import { useEffect, useRef } from "react";

/** While a list is read, which takes from seconds to minutes. */
export const SOON = 2_000;
/** While something is done that nobody waits for at the screen. */
export const LATER = 5_000;

/**
 * Does it again so long after it was done, for as long as `every` is said and the page is looked at. What fails is tried
 * again the next time: what stands there stays.
 */
export const useNowAndThen = (every: number | undefined, act: () => Promise<unknown>): void => {
  const latest = useRef(act);
  latest.current = act;
  useEffect(() => {
    if (every === undefined) return;
    let timer: ReturnType<typeof setTimeout>;
    let over = false;
    const next = () => {
      timer = setTimeout(async () => {
        if (document.visibilityState === "visible") await latest.current().catch(() => undefined);
        if (!over) next();
      }, every);
    };
    next();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [every]);
};
