import { useCallback, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { type Explanation, isIn } from "./stage.ts";

/** By the API's code: an address that was not right, which anybody can send in an app's name. */
const OF_A_LINK = new Set(["redirect_address", "sign_out_address"]);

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
  /** When they got in, where a later line says otherwise. */
  const [gotIn, setGotIn] = useState<string>();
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

  /**
   * When the reader got through since the press, if that was before an address was stopped which
   * anybody's link can send. The explanation says the last alone, so it is read in the log: there
   * an app that then came without showing that it was the app says that they did not get in.
   */
  const through = useCallback(
    async (signal: AbortSignal) => {
      const { value } = await api.get("/audit-log", {}, { about: app, limit: 50 }, { signal });
      const since = before.current ?? null;
      for (const one of value.items) {
        if (since !== null && Date.parse(one.at) <= Date.parse(since)) return undefined;
        const why = (one.details as { why?: string }).why ?? "";
        if (one.kind === "app_request_refused" && !OF_A_LINK.has(why)) return undefined;
        if (one.kind === "app_opened" && one.actor.id === caller.id) return one.at;
      }
      return undefined;
    },
    [api, caller.id, app],
  );

  const done = gotIn !== undefined || (seen !== undefined && isIn(seen));
  useEffect(() => {
    if (since === undefined || done || !reads) return;
    const stop = new AbortController();
    const look = () => {
      if (Date.now() - since > LONGEST) return;
      ask(stop.signal)
        .then(async (latest) => {
          // Without the one from before, this is taken for it: an old one is never shown as new.
          if (before.current === undefined) before.current = latest.at;
          if (latest.at === null || latest.at === before.current) return;
          // Anybody's link can be stopped right after they got in: that says nothing of them.
          if (OF_A_LINK.has(latest.code)) {
            const at = await through(stop.signal);
            if (at !== undefined) {
              setSeen(undefined);
              setGotIn(at);
              readAgain();
              return;
            }
          }
          setSeen(latest);
          if (isIn(latest) || latest.outcome === "stopped") readAgain();
        })
        // Looked at again in a moment.
        .catch(() => {});
    };
    const timer = setInterval(look, EVERY);
    window.addEventListener("focus", look);
    return () => {
      stop.abort();
      clearInterval(timer);
      window.removeEventListener("focus", look);
    };
  }, [since, done, reads, ask, through]);

  /**
   * For the reader's press on a button that opens the app, and for nothing else. Done once what
   * there is at the press is noted, which is before the app may be opened: that was not tried by
   * it, since a link on any page may have asked before.
   */
  const start = useCallback(async () => {
    setSeen(undefined);
    setGotIn(undefined);
    setSince(undefined);
    if (!reads) return;
    before.current = undefined;
    // Somebody may have got in since the page read it.
    readAgain();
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
    setGotIn(undefined);
    setSince(undefined);
  }, []);

  return { watching: since !== undefined, seen, gotIn, start, rest };
};
