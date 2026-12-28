/**
 * Where the app keeps its sign-ins. What is written here is sealed, so whoever reads the store learns
 * no token.
 *
 * A `get` has to give what the last `set` wrote, from every process of the app: a store that is behind
 * gives a refresh token that was used already, and Hallkeep ends the sign-in for that. Workers KV is
 * behind by up to a minute, so it will not do.
 */
export interface Store {
  get(key: string): Promise<string | null | undefined>;
  /** Keeps `value` for `seconds`, in place of what was there. */
  set(key: string, value: string, seconds: number): Promise<void>;
  delete(key: string): Promise<void>;
}

/**
 * A store in the memory of one process: for development, and for an app that runs as one process. A
 * restart signs everyone out. It will not do on Workers, or with several copies of the app.
 */
export function memoryStore(): Store {
  const kept = new Map<string, { value: string; until: number }>();
  let written = 0;
  return {
    async get(key) {
      const entry = kept.get(key);
      if (entry && entry.until > Date.now()) return entry.value;
      kept.delete(key);
      return null;
    },
    async set(key, value, seconds) {
      // What ran out and is never asked for again goes now and then.
      if (++written % 1000 === 0) {
        for (const [key, entry] of kept) if (entry.until <= Date.now()) kept.delete(key);
      }
      kept.set(key, { value, until: Date.now() + seconds * 1000 });
    },
    async delete(key) {
      kept.delete(key);
    },
  };
}
