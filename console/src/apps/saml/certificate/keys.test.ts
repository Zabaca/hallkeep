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
  const [old, now] = [key("old", "former"), key("new", "active")];
  expect(stageOf(login([]))).toBe("none");
  expect(stageOf(login([now]))).toBe("one");
  expect(stageOf(login([now, key("next", "next")]))).toBe("made");
  expect(stageOf(login([now, old], ["wiki"]))).toBe("changing");
  expect(stageOf(login([now, old]))).toBe("changed");
});

test("only apps with SAML have it, and each stays or not", () => {
  const app = (id: string, saml: unknown) => ({ id, title: id, saml }) as App;
  const apps = [app("wiki", {}), app("grafana", null), app("notes", {})];
  const users = usersOf(apps, login([key("new", "active"), key("old", "former")], ["wiki"]));
  expect(users.map(({ app, stays }) => [app.id, stays])).toEqual([
    ["notes", false],
    ["wiki", true],
  ]);
});

test("Home tells of what lets nobody in, then of an end, then of what was left halfway", () => {
  const [old, now] = [key("old", "former"), key("new", "active")];
  const soon = ["saml_certificate_ends"];
  expect(owedOf(login([]), NOW)).toBeUndefined();
  expect(owedOf(login([now]), NOW)).toBeUndefined();
  expect(owedOf(login([closed(now)], [], soon), NOW)).toEqual({ what: "closed", apps: 0 });
  expect(owedOf(login([now, closed(old)], ["wiki"], soon), NOW)).toEqual({
    what: "closed",
    apps: 1,
  });
  // Nobody is answered with it, so nobody misses it.
  expect(owedOf(login([now, closed(old)]), NOW)).toBeUndefined();
  expect(owedOf(login([now], [], soon), NOW)).toMatchObject({ what: "ends" });
  expect(owedOf(login([now, old], ["wiki"]), NOW)).toBeUndefined();
  const long = key("new", "active", "2027-01-13T11:59:59Z");
  expect(owedOf(login([long, old], ["wiki"]), NOW)).toEqual({ what: "left", apps: 1 });
  expect(owedOf(login([long, old]), NOW)).toBeUndefined();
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
        return answers("make", () => ({ ...is, keys: [...is.keys, key("made", "next")] }));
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
  const one = key("one", "active");
  test("is begun with while each app stays, and is no third when it is pressed again", async () => {
    const { api: it, asked } = api(login([one]), "sign made new");
    await expect(begin(it)).rejects.toThrow();
    const got = await begin(it);
    expect(asked).toEqual(["make", "sign made new", "sign made new"]);
    expect(stageOf(got.value)).toBe("changing");
    await begin(it);
    expect(asked.length).toBe(3);
  });

  test("takes the place of one that somebody may have, whatever stops on the way", async () => {
    for (const stops of ["make", "sign made every", "end one"]) {
      const { api: it, asked } = api(login([one]), stops);
      await expect(leaveAtOnce(it, one)).rejects.toThrow();
      const got = await leaveAtOnce(it, one);
      expect(got.value.keys.map((each) => [each.id, each.state])).toEqual([["made", "active"]]);
      expect(asked.filter((what) => what === "make").length).toBe(stops === "make" ? 2 : 1);
      // Once it is gone there is nothing left to do.
      const before = asked.length;
      await leaveAtOnce(it, one);
      expect(asked.length).toBe(before);
    }
  });

  test("ends the one from before after those that stay went over, and never the one that signs", async () => {
    const old = key("one", "former");
    const { api: it, asked } = api(login([key("new", "active"), old], ["wiki"]));
    await leaveAtOnce(it, old);
    expect(asked).toEqual(["sign new every", "end one"]);
  });
});
