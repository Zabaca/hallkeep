import { useCallback, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { type Explanation, isIn } from "./stage.ts";

const EVERY = 2_000;
/** Somebody who has not come by then is setting the app up, or gave up. */
const LONGEST = 5 * 60_000;

/**
 * Looks out for the reader's own next sign-in to an app, from `start` on, and says what came of it
 * so far. What happened is told from the log, so only for whoever may read it.
 */
export const useWatch = (app: string) => {
  const api = useApi();
  const { caller, may } = useOrganization();
  const reads = may("read_audit_log");
  const [since, setSince] = useState<number>();
  const [seen, setSeen] = useState<Explanation>();
  /** When the last one that there was before happened. Undefined until that is known. */
  const before = useRef<string | null>(undefined);

  const ask = useCallback(
    async (signal: AbortSignal) => {
      const asked = { person: caller.id, app };
      const { value } = await api.get("/explanation", {}, asked, { signal });
      return value;
    },
    [api, caller.id, app],
  );

  // What there is already is not what they are about to do. Asked once, and not given up when
  // somebody presses before the answer is here.
  useEffect(() => {
    if (!reads) return;
    const stop = new AbortController();
    ask(stop.signal).then(
      (one) => {
        if (before.current === undefined) before.current = one.at;
      },
      () => {},
    );
    return () => stop.abort();
  }, [reads, ask]);

  const done = seen !== undefined && isIn(seen);
  useEffect(() => {
    if (since === undefined || done || !reads) return;
    const stop = new AbortController();
    const look = () => {
      if (Date.now() - since > LONGEST) return;
      ask(stop.signal).then(
        (one) => {
          // Without the one from before, this is taken for it: an old one is never shown as new.
          if (before.current === undefined) before.current = one.at;
          if (one.at === null || one.at === before.current) return;
          setSeen(one);
          if (isIn(one) || one.outcome === "stopped") readAgain();
        },
        // Looked at again in a moment.
        () => {},
      );
    };
    const timer = setInterval(look, EVERY);
    window.addEventListener("focus", look);
    return () => {
      stop.abort();
      clearInterval(timer);
      window.removeEventListener("focus", look);
    };
  }, [since, done, reads, ask]);

  /**
   * For the reader's press on a button that opens the app, and for nothing else. Done once what
   * there is at the press is noted, which is before the app may be opened: that was not tried by
   * it, since a link on any page may have asked before.
   */
  const start = useCallback(async () => {
    setSeen(undefined);
    setSince(undefined);
    if (!reads) return;
    before.current = undefined;
    try {
      before.current = (await ask(new AbortController().signal)).at;
    } catch {
      // The first look takes its place.
    }
    setSince(Date.now());
  }, [reads, ask]);

  /** Forgets what was seen, until the app is opened again. */
  const rest = useCallback(() => {
    setSeen(undefined);
    setSince(undefined);
  }, []);

  return { watching: since !== undefined, seen, start, rest };
};
