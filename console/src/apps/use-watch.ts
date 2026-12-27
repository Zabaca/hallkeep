import { useCallback, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { WAITS } from "./Open.tsx";
import { type Explanation, isIn } from "./stage.ts";

/** By the API's code: an address that was not right, which anybody can send in an app's name. */
const OF_A_LINK = new Set(["redirect_address", "sign_out_address"]);

const EVERY = 2_000;
/** Somebody who has not come by then is setting the app up, or gave up. */
const LONGEST = 5 * 60_000;
/** For what there is before the app opens, which has to be here while the new tab still waits. */
const NOTED_WITHIN = WAITS - 500;
/** Between two goes at it. */
const PAUSE = 200;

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
  /** That what there was at the press is not known, so nothing that came of it can be told. */
  const [unnoted, setUnnoted] = useState(false);
  /** When the last one that there was at the press happened. Right whenever `since` is set. */
  const before = useRef<string | null>(null);
  const presses = useRef(0);

  const ask = useCallback(
    async (signal: AbortSignal) => {
      const asked = { person: caller.id, app };
      const { value } = await api.get("/explanation", {}, asked, { signal });
      return value;
    },
    [api, caller.id, app],
  );

  /**
   * The reader's last request that was refused. Who would be stopped at something else as things are
   * now, such as for want of access, is told of that alone when asked by name: what the app sent
   * wrong is then found in the log, and explained by its number.
   */
  const refused = useCallback(
    async (signal: AbortSignal) => {
      const { value } = await api.get("/audit-log", {}, { about: [app], limit: 50 }, { signal });
      return value.items.find(
        (one) => one.kind === "app_request_refused" && one.actor.id === caller.id,
      );
    },
    [api, caller.id, app],
  );

  /** What is known of the reader's last try. */
  const last = useCallback(
    async (signal: AbortSignal) => {
      const latest = await ask(signal);
      if (latest.outcome !== "would_stop") return latest;
      const reference = (await refused(signal))?.reference;
      if (!reference) return latest;
      return (await api.get("/explanation", {}, { reference }, { signal })).value;
    },
    [api, ask, refused],
  );

  /**
   * When the reader got through since the press, if that was before an address was stopped which
   * anybody's link can send. The explanation says the last alone, so it is read in the log: there
   * an app that then came without showing that it was the app says that they did not get in.
   */
  const through = useCallback(
    async (signal: AbortSignal) => {
      const { value } = await api.get("/audit-log", {}, { about: [app], limit: 50 }, { signal });
      const since = before.current;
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
      // Not looked for any longer, and so not said to be.
      if (Date.now() - since > LONGEST) {
        setSince(undefined);
        return;
      }
      // An answer that was on its way when something was mended must not bring back what was mended:
      // this effect is cleared only a moment after.
      const press = presses.current;
      const over = () => press !== presses.current;
      last(stop.signal)
        .then(async (latest) => {
          if (over() || latest.at === null || latest.at === before.current) return;
          // Anybody's link can be stopped right after they got in: that says nothing of them.
          if (OF_A_LINK.has(latest.code)) {
            const at = await through(stop.signal);
            if (over()) return;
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
  }, [since, done, reads, last, through]);

  /**
   * For the reader's press on a button that opens the app, and for nothing else. Done once what
   * there is at the press is noted, which is before the app may be opened: that was not tried by
   * it, since a link on any page may have asked before. When it cannot be noted in time, nothing
   * is watched: whatever a look found later might be this try, and might be older.
   */
  const start = useCallback(async () => {
    presses.current += 1;
    const press = presses.current;
    setSeen(undefined);
    setGotIn(undefined);
    setSince(undefined);
    setUnnoted(false);
    if (!reads) return;
    // Somebody may have got in since the page read it.
    readAgain();
    const late = AbortSignal.timeout(NOTED_WITHIN);
    while (press === presses.current) {
      try {
        const { at } = await last(late);
        if (press !== presses.current) return;
        before.current = at;
        setSince(Date.now());
        return;
      } catch {
        if (late.aborted) break;
        // A network that comes or goes breaks off what is under way. The next one gets through.
        await new Promise((go) => setTimeout(go, PAUSE));
      }
    }
    if (press === presses.current) setUnnoted(true);
  }, [reads, last]);

  /** Forgets what was seen, until the app is opened again. */
  const rest = useCallback(() => {
    presses.current += 1;
    setSeen(undefined);
    setGotIn(undefined);
    setSince(undefined);
    setUnnoted(false);
  }, []);

  return { watching: since !== undefined, unnoted, seen, gotIn, start, rest };
};
