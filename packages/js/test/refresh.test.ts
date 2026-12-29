// What a refresh does when another copy of the app does the same, and when Hallkeep answers only a part.

import { afterEach, describe, expect, setSystemTime, test } from "bun:test";
import { createHallkeep } from "../src/index.ts";
import { sealer } from "../src/seal.ts";
import { memoryStore } from "../src/store.ts";
import { LAKESIDE, SECRET, setUp } from "./fake.ts";

afterEach(() => setSystemTime());

const later = (seconds: number) => setSystemTime(new Date(Date.now() + seconds * 1000));

function gate() {
  let open!: () => void;
  let come!: () => void;
  const shut = new Promise<void>((go) => (open = go));
  const reached = new Promise<void>((go) => (come = go));
  return { open, reached, wait: () => (come(), shut) };
}

/** Somebody signed in, at a Hallkeep that gives an answer again as the real one does. */
async function signedIn() {
  const one = setUp();
  one.fake.repeats = true;
  await one.signIn();
  const request = one.browser.request("/");
  /** Another process of the app, whose requests to Hallkeep go through `on`. */
  const copy = (on: (path: string, ask: () => Promise<Response>) => Promise<Response> = (_, ask) => ask()) => {
    const fetch = (async (url: string, init: RequestInit) => on(new URL(url).pathname, () => one.fake.fetch(url, init))) as typeof globalThis.fetch;
    return createHallkeep({ ...one.options, fetch });
  };
  return { ...one, request, copy };
}

describe("two copies of the app", () => {
  test("an answer that comes late does not put a used token back", async () => {
    const { request, copy } = await signedIn();
    const held = gate();
    const slow = copy(async (path, ask) => {
      const answer = await ask();
      if (path === "/oauth/token") await held.wait();
      return answer;
    });
    const quick = copy();
    const first = slow.refresh(request);
    await held.reached;
    expect(await quick.refresh(request)).not.toBeNull();
    expect(await quick.refresh(request)).not.toBeNull();
    held.open();
    expect(await first).not.toBeNull();
    later(280);
    expect(await quick.session(request)).not.toBeNull();
  });

  test("after a lost answer the store is looked at first", async () => {
    const { request, copy } = await signedIn();
    const held = gate();
    let isFirst = true;
    const slow = copy(async (path, ask) => {
      if (path !== "/oauth/token" || !isFirst) return ask();
      isFirst = false;
      await held.wait();
      throw new TypeError("fetch failed");
    });
    const quick = copy();
    const first = slow.refresh(request);
    await held.reached;
    await quick.refresh(request);
    await quick.refresh(request);
    held.open();
    expect(await first).not.toBeNull();
    expect(await quick.refresh(request)).not.toBeNull();
  });

  test("a role that Hallkeep just said is gone does not come back with what the other one wrote", async () => {
    const { fake, app, request, copy } = await signedIn();
    fake.roles[LAKESIDE.id] = ["reader"];
    const [one, two] = [gate(), gate()];
    const waits = (held: ReturnType<typeof gate>) =>
      copy(async (path, ask) => {
        if (path === "/oauth/userinfo") await held.wait();
        return ask();
      });
    const first = waits(one).refresh(request);
    await one.reached;
    const second = waits(two).refresh(request);
    await two.reached;
    one.open();
    expect((await first)!.roles).toEqual(["reader"]);
    expect((await app.session(request))!.roles).toEqual(["reader"]);
    two.open();
    expect((await second)!.roles).toEqual(["reader"]);
  });
});

test("whoever signs out while Hallkeep is asked who they are stays signed out", async () => {
  const { app, request, copy, signOut } = await signedIn();
  const held = gate();
  const slow = copy(async (path, ask) => {
    const answer = await ask();
    if (path === "/oauth/userinfo") await held.wait();
    return answer;
  });
  const first = slow.refresh(request);
  await held.reached;
  await signOut();
  held.open();
  expect(await first).toBeNull();
  expect(await app.session(request)).toBeNull();
});

test("while Hallkeep gives new tokens and does not say who they are, nobody gets the old roles", async () => {
  const { fake, request, copy } = await signedIn();
  let isDown = true;
  const app = copy(async (path, ask) => (isDown && path === "/oauth/userinfo" ? new Response("busy", { status: 503 }) : ask()));
  fake.roles[LAKESIDE.id] = ["reader"];
  for (let round = 0; round < 3; round++) {
    later(280);
    for (let page = 0; page < 3; page++) {
      await expect(app.session(request)).rejects.toMatchObject({ code: "unavailable" });
    }
  }
  // One new token for each time that one ended, and not one for each page.
  expect(fake.refreshes).toBe(3);
  isDown = false;
  expect((await app.session(request))!.roles).toEqual(["reader"]);
  expect(fake.refreshes).toBe(3);
});

test("a sign-in that an earlier version kept, with less in it, counts for nobody", async () => {
  const store = memoryStore();
  const one = setUp({ store });
  await one.signIn();
  let key = "";
  const seen = createHallkeep({ ...one.options, store: { ...store, get: (asked) => ((key = asked.includes(":signed-in:") ? asked : key), store.get(asked)) } });
  expect(await seen.session(one.browser.request("/"))).not.toBeNull();
  const seals = sealer(SECRET);
  const { whole: _, organization: __, roles: ___, ...before } = (await seals.open<Record<string, unknown>>("hallkeep-record", (await store.get(key))!))!;
  await store.set(key, await seals.seal("hallkeep-record", before, 1000), 1000);
  expect(await one.session()).toBeNull();
});
