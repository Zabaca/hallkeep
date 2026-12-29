import { describe, expect, test } from "bun:test";
import type { Api } from "../../../api/client.ts";
import {
  type App,
  begin,
  type Key,
  type Login,
  leaveAtOnce,
  owedOf,
  stageOf,
  usersOf,
} from "./keys.ts";

const NOW = Date.parse("2027-01-20T12:00:00Z");
const key = (id: string, state: Key["state"], since = "2027-01-19T12:00:00Z"): Key => ({
  id,
  state,
  since,
  certificate: { pem: id, fingerprint: id, ends_at: "2032-01-19T12:00:00Z" },
});
const closed = (one: Key): Key => ({ ...one, certificate: null });
const login = (keys: Key[], staying: string[] = [], notes: string[] = []): Login => ({
  id: "https://login.example.com/saml/1",
  sign_in_address: "",
  metadata_address: "",
  keys,
  apps_staying: staying.map((id) => ({ id, name: id, title: id })),
  notes: notes.map((code) => ({ code, detail: "", fix: "" })),
});

test("how far it is follows from the keys and the apps that stay", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active")];
  expect(stageOf(login([]))).toBe("none");
  expect(stageOf(login([now]))).toBe("one");
  expect(stageOf(login([now, key("c-next", "next")]))).toBe("made");
  expect(stageOf(login([now, old], ["wiki"]))).toBe("changing");
  expect(stageOf(login([now, old]))).toBe("changed");
});

test("only apps with SAML have it, and each stays or not", () => {
  const app = (id: string, saml: unknown) => ({ id, title: id, saml }) as App;
  const apps = [app("wiki", {}), app("grafana", null), app("notes", {})];
  const users = usersOf(apps, login([key("b-new", "active"), key("a-old", "former")], ["wiki"]));
  expect(users.map(({ app, isOld }) => [app.id, isOld])).toEqual([
    ["notes", false],
    ["wiki", true],
  ]);
});

test("after all were turned back, the one made later is still the new one", () => {
  const [old, now] = [key("a-old", "active"), key("b-new", "former")];
  const apps = [{ id: "wiki", title: "Wiki", saml: {} } as App];
  const isOld = (staying: string[]) => usersOf(apps, login([old, now], staying))[0]?.isOld;
  expect(stageOf(login([old, now]))).toBe("made");
  expect(isOld([])).toBe(true);
  // Turned back but for one, which is on the new one.
  expect(stageOf(login([old, now], ["wiki"]))).toBe("changing");
  expect(isOld(["wiki"])).toBe(false);
});

test("Home tells of an end as long as an app is answered with that one", () => {
  const ending = (one: Key, ends_at: string): Key => ({
    ...one,
    certificate: { pem: "", fingerprint: "", ends_at },
  });
  const now = key("b-new", "active");
  const old = (ends: string) => ending(key("a-old", "former"), ends);
  const soon = "2027-01-23T12:00:00Z";
  expect(owedOf(login([now, old(soon)], ["wiki"]), NOW)).toEqual({
    what: "ends",
    at: soon,
    over: false,
    apps: 1,
  });
  const over = "2027-01-19T12:00:00Z";
  expect(owedOf(login([now, old(over)], ["wiki"]), NOW)).toMatchObject({ over: true, apps: 1 });
  expect(owedOf(login([now, old(soon)]), NOW)).toBeUndefined();
  // The first of two that end.
  const both = login([ending(now, "2027-01-22T12:00:00Z"), old(soon)], ["wiki"]);
  expect(owedOf(both, NOW)).toMatchObject({ at: "2027-01-22T12:00:00Z", apps: undefined });
});

test("Home tells of what lets nobody in, and of what was left halfway", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active")];
  expect(owedOf(login([]), NOW)).toBeUndefined();
  expect(owedOf(login([now]), NOW)).toBeUndefined();
  expect(owedOf(login([closed(now)]), NOW)).toEqual({ what: "closed", apps: 0 });
  expect(owedOf(login([now, closed(old)], ["wiki"]), NOW)).toEqual({ what: "closed", apps: 1 });
  // Nobody is answered with it, so nobody misses it.
  expect(owedOf(login([now, closed(old)]), NOW)).toBeUndefined();
  expect(owedOf(login([now, old], ["wiki"]), NOW)).toBeUndefined();
  const since = "2027-01-13T11:59:59Z";
  const long = key("b-new", "active", since);
  expect(owedOf(login([long, old], ["wiki"]), NOW)).toEqual({ what: "left", apps: 1 });
  expect(owedOf(login([long, old]), NOW)).toBeUndefined();
  // Turned back but for one: how many are on the old one is not known from here.
  const turned = login([key("a-old", "active", since), key("b-new", "former")], ["wiki"]);
  expect(owedOf(turned, NOW)).toEqual({ what: "left", apps: undefined });
});

/** The API as far as keys go, which notes what it was asked and can fail once. */
const api = (first: Login, failsAt?: string) => {
  let is = first;
  let fails = failsAt;
  const asked: string[] = [];
  const answers = async (what: string, next: () => Login) => {
    asked.push(what);
    if (fails === what) {
      fails = undefined;
      throw new Error(what);
    }
    is = next();
    return { value: is, version: undefined };
  };
  const of = {
    get: async () => ({ value: is, version: undefined }),
    post: (
      path: string,
      { saml_key: id }: { saml_key: string },
      body?: { apps_stay?: boolean },
    ) => {
      if (path === "/saml/keys") {
        return answers("make", () => ({ ...is, keys: [...is.keys, key("b-made", "next")] }));
      }
      const what = `sign ${id} ${body?.apps_stay === true ? "new" : "every"}`;
      return answers(what, () => ({
        ...is,
        keys: is.keys.map((one) => ({ ...one, state: one.id === id ? "active" : "former" })),
        apps_staying: body?.apps_stay === true ? [{ id: "wiki", name: "wiki", title: "Wiki" }] : [],
      }));
    },
    remove: (_: string, { saml_key: id }: { saml_key: string }) =>
      answers(`end ${id}`, () => ({ ...is, keys: is.keys.filter((one) => one.id !== id) })),
  };
  return { api: of as unknown as Api, asked };
};

describe("a new one", () => {
  const one = key("a-one", "active");
  test("is begun with while each app stays, and is no third when it is pressed again", async () => {
    const { api: it, asked } = api(login([one]), "sign b-made new");
    await expect(begin(it)).rejects.toThrow();
    const got = await begin(it);
    expect(asked).toEqual(["make", "sign b-made new", "sign b-made new"]);
    expect(stageOf(got.value)).toBe("changing");
    await begin(it);
    expect(asked.length).toBe(3);
  });

  test("is begun with again after all were turned back, and none is made", async () => {
    const { api: it, asked } = api(login([one, key("b-made", "former")]));
    expect(stageOf((await begin(it)).value)).toBe("changing");
    expect(asked).toEqual(["sign b-made new"]);
  });

  test("takes the place of one that somebody may have, whatever stops on the way", async () => {
    for (const stops of ["make", "sign b-made every", "end a-one"]) {
      const { api: it, asked } = api(login([one]), stops);
      await expect(leaveAtOnce(it, one)).rejects.toThrow();
      const got = await leaveAtOnce(it, one);
      expect(got.value.keys.map((each) => [each.id, each.state])).toEqual([["b-made", "active"]]);
      expect(asked.filter((what) => what === "make").length).toBe(stops === "make" ? 2 : 1);
      // Once it is gone there is nothing left to do.
      const before = asked.length;
      await leaveAtOnce(it, one);
      expect(asked.length).toBe(before);
    }
  });

  test("ends the one from before after those that stay went over, and never the one that signs", async () => {
    const old = key("a-one", "former");
    const { api: it, asked } = api(login([key("b-new", "active"), old], ["wiki"]));
    await leaveAtOnce(it, old);
    expect(asked).toEqual(["sign b-new every", "end a-one"]);
  });
});
