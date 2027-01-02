import { useCallback, useEffect, useState } from "react";

/** So long what stands below waits at most: whoever has something to do there is not held by a slow list. */
const WAITS = 1_000;

/**
 * Whether what stands below a part of a page is to be shown: once that part has said that all of it is here, or
 * after a moment without that. It stays so.
 */
export const useIsHere = (): [boolean, () => void] => {
  const [isHere, setHere] = useState(false);
  const here = useCallback(() => setHere(true), []);
  useEffect(() => {
    const timer = setTimeout(here, WAITS);
    return () => clearTimeout(timer);
  }, [here]);
  return [isHere, here];
};
