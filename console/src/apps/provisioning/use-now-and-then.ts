import { useEffect, useRef } from "react";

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
