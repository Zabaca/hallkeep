import { type RefObject, useEffect, useState } from "react";
import { flushSync } from "react-dom";
import { moment, momentInFull } from "./moment.ts";

/** What is printed is the page as it stands, with every part of it open. */
export const useOpenedToPrint = (page: RefObject<HTMLElement | null>): void => {
  useEffect(() => {
    let closed: HTMLDetailsElement[] = [];
    const open = () => {
      closed = [...(page.current?.querySelectorAll("details:not([open])") ?? [])] as never;
      for (const one of closed) one.open = true;
    };
    const close = () => {
      for (const one of closed) one.open = false;
      closed = [];
    };
    window.addEventListener("beforeprint", open);
    window.addEventListener("afterprint", close);
    return () => {
      window.removeEventListener("beforeprint", open);
      window.removeEventListener("afterprint", close);
    };
  }, [page]);
};

/**
 * How a time in a report is said, and whether it is on paper. Paper is read on another day and by somebody
 * else, so it has the date where the page says "today", and a name where the page says "you".
 */
export const useSaid = (): { onPaper: boolean; when: (at: string) => string } => {
  const [onPaper, setOnPaper] = useState(false);
  useEffect(() => {
    // At once: the page is taken as it stands when this returns.
    const on = () => flushSync(() => setOnPaper(true));
    const off = () => setOnPaper(false);
    window.addEventListener("beforeprint", on);
    window.addEventListener("afterprint", off);
    return () => {
      window.removeEventListener("beforeprint", on);
      window.removeEventListener("afterprint", off);
    };
  }, []);
  return { onPaper, when: onPaper ? momentInFull : moment };
};
