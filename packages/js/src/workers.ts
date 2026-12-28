// A store for Cloudflare Workers, in Durable Objects: what one request wrote, the next one reads,
// wherever it runs. Each sign-in has an object of its own.

import type { Store } from "./store.ts";

/** What is used of a Durable Object's storage. */
interface Storage {
  get(key: string): Promise<unknown>;
  put(key: string, value: unknown): Promise<void>;
  deleteAll(): Promise<void>;
  setAlarm(at: number): Promise<void>;
  deleteAlarm(): Promise<void>;
}

/** What is used of a binding to Durable Objects. */
export interface Namespace {
  idFromName(name: string): unknown;
  get(id: never): { fetch(url: string, init?: RequestInit): Promise<Response> };
}

interface Entry {
  value: string;
  until: number;
}

/** The Durable Object. Export it from the Worker and bind it. */
export class HallkeepStore {
  private readonly storage: Storage;

  constructor(state: { storage: Storage }) {
    this.storage = state.storage;
  }

  async fetch(request: Request): Promise<Response> {
    if (request.method === "PUT") {
      const { value, seconds } = (await request.json()) as { value: string; seconds: number };
      const until = Date.now() + seconds * 1000;
      await this.storage.put("entry", { value, until } satisfies Entry);
      await this.storage.setAlarm(until);
    } else if (request.method === "DELETE") {
      await this.storage.deleteAlarm();
      await this.storage.deleteAll();
    } else {
      const entry = (await this.storage.get("entry")) as Entry | undefined;
      return Response.json({ value: entry && entry.until > Date.now() ? entry.value : null });
    }
    return new Response(null, { status: 204 });
  }

  /** What ran out is removed. */
  async alarm(): Promise<void> {
    await this.storage.deleteAll();
  }
}

/** The store over the binding: `durableStore(env.HALLKEEP)`. */
export function durableStore(namespace: Namespace): Store {
  async function call(key: string, init?: RequestInit): Promise<Response> {
    const object = namespace.get(namespace.idFromName(key) as never);
    const answer = await object.fetch("https://store.invalid/", init);
    if (!answer.ok) throw new Error(`the store answered ${answer.status}`);
    return answer;
  }
  return {
    async get(key) {
      return ((await (await call(key)).json()) as { value: string | null }).value;
    },
    async set(key, value, seconds) {
      await call(key, { method: "PUT", body: JSON.stringify({ value, seconds }) });
    },
    async delete(key) {
      await call(key, { method: "DELETE" });
    },
  };
}
