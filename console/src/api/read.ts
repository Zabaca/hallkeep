import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import type { Load } from "../lib/load.ts";
import { loading, ready } from "../lib/load.ts";
import { type Problem, ProblemError, toProblem } from "../lib/problem.ts";
import { words } from "../lib/problem.words.ts";
import { type Answer, type Got, type Params, type Path, type Query, whoAmI } from "./client.ts";
import { useApi } from "./organization.ts";

/*
 * What was read, kept by what was asked. A screen that comes back shows it at once and reads it again
 * behind that. After every change, all that is on screen is read again: what one change does to
 * another list is the server's to know.
 */

/** For how long something is not read again only because someone looks at it. */
const FRESH = 5_000;
/** How much is kept that nobody looks at. */
const KEPT = 60;

class Reading<T> {
  private load: Load<Got<T>> = loading;
  private readonly listeners = new Set<() => void>();
  private turn = 0;
  private at = 0;
  readonly fetch: () => Promise<Got<T>>;
  /** Why the last try came to nothing, also when what was read before is still shown. */
  failed: Problem | undefined;

  constructor(fetch: () => Promise<Got<T>>) {
    this.fetch = fetch;
  }

  readonly get = (): Load<Got<T>> => this.load;

  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  get watched(): boolean {
    return this.listeners.size > 0;
  }

  private set(load: Load<Got<T>>): void {
    this.load = load;
    for (const listener of this.listeners) listener();
  }

  /** Reads it again. What is there stays until the answer comes, and the last one asked wins. */
  readonly again = async (): Promise<Got<T> | undefined> => {
    this.turn += 1;
    const turn = this.turn;
    this.at = Date.now();
    try {
      const got = await this.fetch();
      if (turn === this.turn) {
        this.failed = undefined;
        this.set(ready(got));
      }
      return got;
    } catch (thrown) {
      if (turn !== this.turn) return undefined;
      const problem = toProblem(thrown);
      this.failed = problem;
      this.at = 0;
      // What was read stays while the server is away or the session is over. When the thing itself
      // is gone or no longer theirs to see, it goes.
      const stays = !/_not_found$|^not_permitted$/.test(problem.code);
      if (this.load.state === "ready" && stays) return undefined;
      this.set({ state: "failed", problem, retry: this.retry });
      return undefined;
    }
  };

  /** The same for someone who needs the answer: throws when none came. */
  readonly fresh = async (): Promise<Got<T>> => {
    const got = await this.again();
    if (got !== undefined) return got;
    throw new ProblemError(this.failed ?? words.unexpected);
  };

  private readonly retry = (): void => {
    this.set(loading);
    this.again();
  };

  readonly look = (): void => {
    if (Date.now() - this.at > FRESH) this.again();
  };
}

const readings = new Map<string, Reading<unknown>>();

const readingOf = <T>(key: string, fetch: () => Promise<Got<T>>): Reading<T> => {
  const known = readings.get(key);
  if (known !== undefined) return known as Reading<T>;
  for (const [old, reading] of readings) {
    if (readings.size < KEPT) break;
    if (!reading.watched) readings.delete(old);
  }
  const made = new Reading(fetch);
  readings.set(key, made as Reading<unknown>);
  return made;
};

/** Reads all that is on screen again, and forgets the rest. Done when all of it has come. */
export const readAgain = async (): Promise<void> => {
  const watched: Promise<unknown>[] = [];
  for (const [key, reading] of readings) {
    if (reading.watched) watched.push(reading.again());
    else readings.delete(key);
  }
  await Promise.all(watched);
};

// Someone who comes back to the tab sees what is there now.
if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "visible") return;
    for (const reading of readings.values()) if (reading.watched) reading.look();
  });
}

const useReading = <T>(key: string, fetch: () => Promise<Got<T>>): Reading<T> => {
  // What is asked is all in the key, so the first way to ask it is as good as the next.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
  const reading = useMemo(() => readingOf(key, fetch), [key]);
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
}

const keyOf = (organization: string, path: string, ...asked: unknown[]) =>
  JSON.stringify([organization, path, ...asked]);

/** One thing, or the first page of a list. */
export const useRead = <P extends Path<"get">>(
  path: P,
  params: Params<P>,
  query?: Query<P>,
): Read<Answer<"get", P>> => {
  const api = useApi();
  const reading = useReading(keyOf(api.organization, path, params, query), () =>
    api.get(path, params, query),
  );
  const load = reading.get();
  return {
    load: shownOf(load),
    version: load.state === "ready" ? load.value.version : undefined,
    fresh: reading.fresh,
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
}

/** The most that the API gives at once. */
const PAGE = 200;

/** How many pages of each list are shown, for as long as the tab is open. */
const pages = new Map<string, number>();

/** A list, as far as it was asked for. */
export const useList = <P extends ListPath>(
  path: P,
  params: Params<P>,
  query?: Omit<Query<P>, "limit" | "after">,
  page: number = PAGE,
): ReadList<Item<P>> => {
  const api = useApi();
  const key = keyOf(api.organization, path, params, query, page);
  const reading = useReading(key, async () => {
    const items: Item<P>[] = [];
    let next: string | null = null;
    for (let at = 0; at < (pages.get(key) ?? 1); at += 1) {
      const asked = { ...query, limit: page, ...(next === null ? {} : { after: next }) };
      const { value } = await api.get(path, params, asked as unknown as Query<P>);
      const list = value as { items: Item<P>[]; next: string | null };
      items.push(...list.items);
      next = list.next;
      if (next === null) break;
    }
    return { value: { items, more: next !== null } };
  });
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
  };
};

/** Who is signed in, and where. */
export const useMe = () => {
  const reading = useReading("me", () => whoAmI());
  return { load: shownOf(reading.get()), again: reading.again };
};
