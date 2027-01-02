import { type RefObject, useEffect, useRef } from "react";
import { moveFocus } from "../lib/focus.ts";

/**
 * The button that turns an app on is gone once it has worked, so the focus goes to what stands there then. What
 * comes back is called when the press has worked: an app that somebody else turned on moves nobody.
 */
export const useAfterTurningOn = (enabled: boolean, there: RefObject<HTMLElement | null>) => {
  const pressed = useRef(false);
  useEffect(() => {
    if (!enabled || !pressed.current) return;
    pressed.current = false;
    moveFocus(there.current);
  }, [enabled, there]);
  return () => {
    pressed.current = true;
  };
};
