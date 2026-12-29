import { type RefObject, useEffect } from "react";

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
