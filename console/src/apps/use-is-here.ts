import { useCallback, useState } from "react";

/** Whether a part of a page has said that all of it is here, and what it says it with. It stays so. */
export const useIsHere = (): [boolean, () => void] => {
  const [isHere, setHere] = useState(false);
  return [isHere, useCallback(() => setHere(true), [])];
};
