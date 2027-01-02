import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import type { Load } from "../lib/load.ts";
import { loading, ready } from "../lib/load.ts";
import { toProblem } from "../lib/problem.ts";
import {
  type Answer,
  type Api,
  type Got,
  onUnsure,
  type Params,
  type Path,
  type Query,
  whoAmI,
} from "./client.ts";
import { useApi, useOrganization } from "./organization.ts";

/*
 * What was read, kept by who asked and what for. A screen that comes back shows it at once and reads
 * it again behind that. After every change, all that is on screen is read again: what one change does
 * to another list is the server's to know.
 */

/** For how long something is not read again only because someone looks at it. */
const FRESH = 5_000;
/** How much is kept that nobody looks at. */
const KEPT = 60;

let isHeld = async (): Promise<boolean> => false;

/** Asked before what was read is taken off the page for a refusal: true keeps it there. */
export const keptWhile = (ask: () => Promise<boolean>): void => {
  isHeld = ask;
};

/** Whether somebody else may be at the browser. Then only what is on the screen is remembered. */
let isShut = false;

/** Says whether somebody else may be there. Once that is over, what is on screen is read again. */
export const shutAway = (is: boolean): void => {
  const was = isShut;
  isShut = is;
  if (was && !is) readAgain();
};

/** Who is told that something came, or did not. */
const watchers = new Set<() => void>();
const tellWatchers = () => {
  for (const watcher of watchers) watcher();
};

class Reading<T> {
  private load: Load<Got<T>> = loading;
  private readonly listeners = new Set<() => void>();
  private turn = 0;
  private at = 0;
  private readonly fetch: () => Promise<Got<T>>;
  private readonly keepsFor: number;
  /** Whether what is shown is from before a try that came to nothing. */
  outOfDate = false;
  /** Whether what is shown was taken from memory, and no answer has come to it since. */
  private isRemembered = false;

  constructor(fetch: () => Promise<Got<T>>, keepsFor: number) {
    this.fetch = fetch;
    this.keepsFor = keepsFor;
  }

  readonly get = (): Load<Got<T>> => this.load;

  readonly subscribe = (listener: () => void) => {
    if (!this.watched && this.load.state === "ready") this.isRemembered = true;
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
      if (this.outOfDate) tellWatchers();
    };
  };

  get watched(): boolean {
    return this.listeners.size > 0;
  }

  /** Whoever comes to the page has before them what is on it, wherever it was taken from. */
  readonly onScreen = (): void => {
    this.isRemembered = false;
  };

  private set(load: Load<Got<T>>, outOfDate = false): void {
    this.load = load;
    this.outOfDate = outOfDate;
    for (const listener of this.listeners) listener();
    tellWatchers();
  }

  /** What is there now, as the answer to a change said. No older answer comes over it. */
  readonly put = (got: Got<T>): void => {
    this.turn += 1;
    this.set(ready(got));
  };

  /**
   * Reads it for someone who needs the answer and sees to it when none comes. The last one asked is
   * the one that is shown.
   */
  readonly fresh = async (): Promise<Got<T>> => {
    this.turn += 1;
    const turn = this.turn;
    this.at = Date.now();
    const got = await this.fetch();
    if (turn === this.turn) {
      this.isRemembered = false;
      this.set(ready(got));
    }
    return got;
  };

  /** Reads it again behind what is there, which stays until the answer comes. */
  readonly again = async (): Promise<void> => {
    const asked = this.fresh();
    const { turn } = this;
    try {
      await asked;
    } catch (thrown) {
      if (turn !== this.turn) return;
      const problem = toProblem(thrown);
      // What was read stays while the server is away or the session is over. When the thing itself
      // is gone or no longer theirs to see, it goes.
      const isGone = /_not_found$|^not_permitted$/.test(problem.code);
      const isShown = this.load.state === "ready";
      // Somebody else's refusal leaves what was on the screen. What came from memory for them goes.
      const held = isShown && isGone && (await isHeld());
      const stays = isShown && (!isGone || (held && !this.isRemembered));
      if (turn !== this.turn) return;
      this.at = 0;
      if (stays) this.set(this.load, true);
      else this.set({ state: "failed", problem, retry: this.retry });
    }
  };

  private readonly retry = (): void => {
    this.set(loading);
    this.again();
  };

  readonly look = (): void => {
    if (Date.now() - this.at > this.keepsFor) this.again();
  };
}

const readings = new Map<string, Reading<unknown>>();

const readingOf = <T>(key: string, fetch: () => Promise<Got<T>>, keepsFor: number): Reading<T> => {
  const known = readings.get(key);
  // While somebody else may be there, what is not on the screen is read anew for whoever opens it.
  if (known !== undefined && (!isShut || known.watched)) return known as Reading<T>;
  for (const [old, reading] of readings) {
    if (readings.size < KEPT) break;
    if (!reading.watched) readings.delete(old);
  }
  const made = new Reading(fetch, keepsFor);
  readings.set(key, made as unknown as Reading<unknown>);
  return made;
};

/**
 * Reads all that is on screen again, and forgets the rest. Done when all of it has come or failed;
 * what failed is said by `useOutOfDate`, so a change need not wait for it.
 */
export const readAgain = async (): Promise<void> => {
  const watched: Promise<unknown>[] = [];
  for (const [key, reading] of readings) {
    if (reading.watched) watched.push(reading.again());
    else readings.delete(key);
  }
  await Promise.all(watched);
};

// A change whose answer was lost may have been made, so what is on screen is looked up.
onUnsure(readAgain);

/** Whether something on screen could not be read again. */
export const useOutOfDate = (): boolean =>
  useSyncExternalStore(
    (tell) => {
      watchers.add(tell);
      return () => watchers.delete(tell);
    },
    () => [...readings.values()].some((reading) => reading.watched && reading.outOfDate),
  );

// Someone who comes back to the page sees what is there now, and who is signed in now.
if (typeof document !== "undefined") {
  const look = () => {
    if (document.visibilityState !== "visible") return;
    for (const reading of readings.values()) {
      if (!reading.watched) continue;
      reading.onScreen();
      reading.look();
    }
  };
  document.addEventListener("visibilitychange", look);
  window.addEventListener("focus", look);
}

/** What `keyOf` made of who asked and what for. */
const partsOf = (key: string): unknown[] => (key.startsWith("[") ? JSON.parse(key) : []);

const useReading = <T>(key: string, fetch: () => Promise<Got<T>>, keepsFor = FRESH): Reading<T> => {
  // What is asked is all in the key, so the first way to ask it is as good as the next.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
  const reading = useMemo(() => readingOf(key, fetch, keepsFor), [key]);
  useSyncExternalStore(reading.subscribe, reading.get);
  useEffect(() => reading.look(), [reading]);
  return reading;
};

const shownOf = <T>(load: Load<Got<T>>): Load<T> =>
  load.state === "ready" ? ready(load.value.value) : load;

export interface Read<T> {
  load: Load<T>;
  /** Of what is loaded, when it has one. */
  version: string | undefined;
  /** Reads it again, and gives what came. Throws the problem when nothing did. */
  fresh: () => Promise<Got<T>>;
  /** Shows what the answer to a change said is there now. */
  put: (got: Got<T>) => void;
}

/** By the caller, whose id is another one in each organization, so nobody sees what another read. */
const keyOf = (caller: string, path: string, ...asked: unknown[]) =>
  JSON.stringify([caller, path, ...asked]);

/** One thing, or the first page of a list. */
export const useRead = <P extends Path<"get">>(
  path: P,
  params: Params<P>,
  query?: Query<P>,
): Read<Answer<"get", P>> => {
  const api = useApi();
  const { caller } = useOrganization();
  const reading = useReading(keyOf(caller.id, path, params, query), () =>
    api.get(path, params, query),
  );
  const load = reading.get();
  return {
    load: shownOf(load),
    version: load.state === "ready" ? load.value.version : undefined,
    fresh: reading.fresh,
    put: reading.put,
  };
};

type ListPath = {
  [P in Path<"get">]: Answer<"get", P> extends { items: unknown[]; next: string | null }
    ? P
    : never;
}[Path<"get">];

type Item<P extends ListPath> = Answer<"get", P> extends { items: (infer I)[] } ? I : never;

export interface ReadList<T> {
  load: Load<T[]>;
  /** Reads what comes after these. Not there when these are all. */
  more: (() => Promise<unknown>) | undefined;
  /** How many there are in all, on every page. Only the lists that say so. */
  total: number | undefined;
  /** Reads what is shown of it once more, for a list that changes while somebody looks at it. */
  fresh?: () => Promise<unknown>;
}

/** The most that the API gives at once. */
const PAGE = 200;

/** How many pages of each list are shown, for as long as the tab is open. */
const pages = new Map<string, number>();

/** So many pages of a list, or all that there are. */
const pagesOf = async <P extends ListPath>(
  api: Api,
  path: P,
  params: Params<P>,
  query: object | undefined,
  page: number,
  upTo: () => number,
) => {
  const items: Item<P>[] = [];
  let next: string | null = null;
  let total: number | undefined;
  for (let at = 0; at < upTo(); at += 1) {
    const asked = { ...query, limit: page, ...(next === null ? {} : { after: next }) };
    const { value } = await api.get(path, params, asked as unknown as Query<P>);
    const list = value as { items: Item<P>[]; next: string | null; total?: number };
    total = list.total;
    items.push(...list.items);
    next = list.next;
    if (next === null) break;
  }
  return { value: { items, more: next !== null, total } };
};

/** A whole list, for what may only be said when each of them was looked at. */
export const useAll = <P extends ListPath>(
  path: P,
  params: Params<P>,
  query?: Omit<Query<P>, "limit" | "after">,
): { load: Load<Item<P>[]> } => {
  const api = useApi();
  const { caller } = useOrganization();
  const reading = useReading(keyOf(caller.id, path, params, query, "all"), () =>
    pagesOf(api, path, params, query, PAGE, () => Number.POSITIVE_INFINITY),
  );
  const load = reading.get();
  return { load: load.state === "ready" ? ready(load.value.value.items) : load };
};

/** A list, as far as it was asked for. */
export const useList = <P extends ListPath>(
  path: P,
  params: Params<P>,
  query?: Omit<Query<P>, "limit" | "after">,
  page: number = PAGE,
): Required<Pick<ReadList<Item<P>>, "fresh">> & ReadList<Item<P>> => {
  const api = useApi();
  const { caller } = useOrganization();
  const key = keyOf(caller.id, path, params, query, page);
  const reading = useReading(key, () =>
    pagesOf(api, path, params, query, page, () => pages.get(key) ?? 1),
  );
  const load = reading.get();
  const more = useCallback(async () => {
    const shown = pages.get(key) ?? 1;
    pages.set(key, shown + 1);
    try {
      await reading.fresh();
    } catch (thrown) {
      pages.set(key, shown);
      throw thrown;
    }
  }, [key, reading]);
  return {
    load: load.state === "ready" ? ready(load.value.value.items) : load,
    more: load.state === "ready" && load.value.value.more ? more : undefined,
    total: load.state === "ready" ? load.value.value.total : undefined,
    fresh: reading.fresh,
  };
};

/**
 * Shows in every list of a path what a change did to it, before the lists are read again and also when
 * that fails. With `params`, only in the lists of that one thing.
 */
export const useInLists = () => {
  const { caller } = useOrganization();
  return useCallback(
    <P extends ListPath>(
      path: P,
      change: (items: Item<P>[]) => Item<P>[],
      params?: Params<P>,
    ): void => {
      for (const [key, reading] of readings) {
        const [who, what, of] = partsOf(key);
        const theirs = params === undefined || JSON.stringify(of) === JSON.stringify(params);
        if (who !== caller.id || what !== path || !theirs) continue;
        const load = reading.get() as Load<Got<{ items: Item<P>[] }>>;
        if (load.state !== "ready") continue;
        const { value } = load.value;
        reading.put({ ...load.value, value: { ...value, items: change(value.items) } });
      }
    },
    [caller.id],
  );
};

/** Who is signed in, and where. Looked up whenever someone comes back: it may be someone else. */
export const useMe = () => {
  const reading = useReading("me", () => whoAmI(), 1_000);
  return { load: shownOf(reading.get()) };
};
