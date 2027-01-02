import { type KeyboardEvent, type MouseEvent, type RefObject, useEffect, useRef } from "react";

/** For how long something has to have been in view before a press can be meant for it. */
export const MOMENT = 500;

/**
 * For what takes the place of something that was just pressed. The second click of a double click, or a key that is held,
 * would press the button that stands there by then. So a button in here takes only a press that began after `seen` was in
 * view for a moment, or this was on the page for one where there is no `seen`. `onTakes` is told when that is. The way
 * out of a dialog loses nothing, and takes a fresh key at once.
 */
export const usePressedAnew = (
  isInPlace: boolean,
  seen?: RefObject<HTMLElement | null> | undefined,
  onTakes?: (takes: true) => void,
  isWayOut = false,
) => {
  const takes = useRef(!isInPlace);
  useEffect(() => {
    if (takes.current || seen?.current === null) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const waits = () => {
      timer = setTimeout(() => {
        takes.current = true;
        onTakes?.(true);
      }, MOMENT);
    };
    if (seen === undefined) {
      waits();
      return () => clearTimeout(timer);
    }
    const looks = new IntersectionObserver((all) => {
      if (timer !== undefined || !all.some((one) => one.isIntersecting)) return;
      waits();
    });
    looks.observe(seen.current);
    return () => {
      looks.disconnect();
      clearTimeout(timer);
    };
  }, [seen, onTakes]);
  return usePresses(takes, isWayOut);
};

/**
 * Lets a press through only when `takes` was so as it began, and still is. Of a way out, a key or a program's press is
 * meant at any time, and only a key that is held down or a pointer that came down too soon is not.
 */
export const usePresses = (takes: RefObject<boolean>, isWayOut = false) => {
  /** Whether the last press began when it could be meant. Nothing began where a program presses, as a screen reader does. */
  const isMeant = useRef(true);
  return {
    onPointerDownCapture: () => {
      isMeant.current = takes.current;
    },
    onKeyDownCapture: ({ repeat }: KeyboardEvent) => {
      isMeant.current = (isWayOut || takes.current) && !repeat;
    },
    onClickCapture: (event: MouseEvent) => {
      const isButton = event.target instanceof Element && event.target.closest("button") !== null;
      const counts = (isWayOut || takes.current) && isMeant.current;
      // Each press by itself: the next one can come without a pointer or a key.
      isMeant.current = true;
      if (!isButton || counts) return;
      event.preventDefault();
      event.stopPropagation();
    },
  };
};
