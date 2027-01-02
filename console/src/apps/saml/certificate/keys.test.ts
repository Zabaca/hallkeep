import { describe, expect, test } from "bun:test";
import type { Api } from "../../../api/client.ts";
import { ProblemError } from "../../../lib/problem.ts";
import { words } from "./Certificate.words.ts";
import {
  type App,
  answeredWith,
  begin,
  endShut,
  hadOld,
  isBelow,
  isOver,
  type Key,
  type Login,
  leaveAtOnce,
  owedOf,
  stageOf,
  stateOf,
  takeAway,
  usersOf,
} from "./keys.ts";
import { shutSays } from "./says.ts";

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

test("when the one that signs does not open, those that stay with the other get in", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active")];
  expect(owedOf(login([closed(now), old], ["wiki"]), NOW)).toEqual({ what: "one closed" });
  expect(owedOf(login([closed(now), old]), NOW)).toEqual({ what: "closed", apps: 0 });
  expect(owedOf(login([closed(now), closed(old)], ["wiki"]), NOW)).toEqual({
    what: "closed",
    apps: 0,
  });
});

const app = (id: string, created_at = "2027-01-01T12:00:00Z") =>
  ({ id, title: id, saml: {}, created_at }) as App;
const [wiki, notes] = [app("wiki"), app("notes")];
const ids = (apps: readonly App[]) => apps.map((one) => one.id);

test("which apps an end stops is known for each of the two, whichever signs", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active")];
  const going = login([now, old], ["wiki"]);
  expect(ids(answeredWith([wiki, notes], going, old))).toEqual(["wiki"]);
  expect(ids(answeredWith([wiki, notes], going, now))).toEqual(["notes"]);
  const back = login([key("a-old", "active"), key("b-new", "former")], ["wiki"]);
  expect(ids(answeredWith([wiki, notes], back, old))).toEqual(["notes"]);
  expect(ids(answeredWith([wiki, notes], back, now))).toEqual(["wiki"]);
  expect(ids(answeredWith([wiki, notes], login([now]), now))).toEqual(["notes", "wiki"]);
});

test("an app that was added with the new one never had the old one", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active", "2027-01-19T12:00:00Z")];
  const going = login([now, old], ["wiki"]);
  const ledger = app("ledger", "2027-01-19T12:00:01Z");
  expect(hadOld(ledger, going, new Set())).toBe(false);
  expect(hadOld(wiki, going, new Set())).toBe(true);
  // It was put on the old one and came back since.
  expect(hadOld(ledger, going, new Set(["ledger"]))).toBe(true);
  // New ones get the old one again.
  const back = login([key("a-old", "active"), key("b-new", "former")], ["ledger"]);
  expect(hadOld(ledger, back, new Set())).toBe(true);
});

test("what stands below is the new one only where it is alone and opens", () => {
  const [old, now] = [key("a-old", "former"), key("b-new", "active")];
  const at = (is: Login) => isBelow(stateOf(is, []));
  expect(at(login([now]))).toBe(true);
  expect(at(login([closed(now)]))).toBe(false);
  expect(at(login([now, old]))).toBe(false);
});

describe("in every state that there is", () => {
  const both = [notes, wiki];
  const past = { pem: "", fingerprint: "", ends_at: "2020-01-01T12:00:00Z" };
  // Which signs, and whether the other one did before. Then who stays with that.
  const states = [
    { signs: "old", beside: "next", staying: [[]] },
    { signs: "old", beside: "former", staying: [[], ["wiki"], ["notes", "wiki"]] },
    { signs: "new", beside: "former", staying: [[], ["wiki"], ["notes", "wiki"]] },
  ] as const;
  const table = states.flatMap(({ signs, beside, staying }) =>
    staying.flatMap((stays) =>
      (["none", "old", "new", "both"] as const).flatMap((shut) =>
        [false, true].map((isPast) => {
          const make = (id: string, name: "old" | "new") => {
            const one = key(id, signs === name ? "active" : beside);
            if (shut === name || shut === "both") return closed(one);
            return isPast && name === "old" ? { ...one, certificate: past } : one;
          };
          const [old, next] = [make("a-old", "old"), make("b-new", "new")];
          const state = stateOf(login([next, old], [...stays]), both, NOW);
          return { signs, beside, stays, shut, isPast, state, says: shutSays(state).join(" ") };
        }),
      ),
    ),
  );

  test("nobody is told that all is well, or of an app on another key than its own", () => {
    for (const { signs, stays, shut, state, says } of table) {
      const isOnOld = (app: App) => (signs === "old") !== stays.some((id: string) => id === app.id);
      const onShut = both.filter(
        (app) => shut === "both" || shut === (isOnOld(app) ? "old" : "new"),
      );
      expect(ids(state.stop)).toEqual(ids(onShut));
      expect(says).not.toMatch(/all goes on|nothing is to be done|kept out/);
      if (shut === "none") expect(says).toBe("");
      if (shut !== "old" && shut !== "new") continue;
      const named = /Nobody can sign in to \d apps? \((.*?)\)/.exec(says)?.[1];
      expect(named).toBe(onShut.length === 0 ? undefined : ids(onShut).join(" and "));
      expect(says).toContain(`The key of the ${shut} certificate does not open.`);
      // The others can lack the one that they are answered with.
      const others = both.length - onShut.length;
      expect(says.includes("does not have that lets nobody in")).toBe(others > 0);
    }
  });

  test("the certificate that apps went over to is shown as long as there are two", () => {
    for (const { signs, beside, stays, shut, state } of table) {
      const onNew = signs === "new" ? both.length - stays.length : stays.length;
      const isNew = onNew > 0 && shut !== "new" && shut !== "both";
      const isBack = signs === "old" && beside === "former" && onNew < both.length;
      const isOld = isBack && shut !== "old" && shut !== "both";
      expect(ids(state.lacking as unknown as App[])).toEqual([
        ...(isNew ? ["b-new"] : []),
        ...(isOld ? ["a-old"] : []),
      ]);
    }
    expect(stateOf(login([key("b-new", "active")]), both).lacking).toEqual([]);
  });

  test("there is no way on only where an app stays with one past its end, and that is said", () => {
    for (const { signs, stays, shut, isPast, state, says } of table) {
      const isOver = signs === "new" && shut === "new" && isPast;
      expect(state.leftIsOver).toBe(isOver);
      expect(state.isStuck).toBe(isOver && stays.length > 0);
      expect(says.includes("go on here")).toBe(shut !== "none" && !state.isStuck);
      expect(says.includes("from Hallkeep: then both")).toBe(state.isStuck);
    }
  });
});

test("whoever goes on with what somebody else began is told of those before, too", () => {
  const all = ["Notes", "Wiki", "Zulip"];
  expect(words.outNow(all, ["Zulip"], [])).toContain(
    "into each app that does not have it, Zulip among them: before that",
  );
  expect(words.outNow(all, all, [])).toContain("into each of them: before that");
  expect(words.outNow(["Wiki"], ["Wiki"], [])).toContain("into Wiki: before that");
  for (const one of [[], ["Zulip"]]) expect(words.shut.ended(one)).toContain("app that does not");
  expect(words.outNow(all, [], [])).toContain("An app that does not have the new certificate");
});

/** What happens beside whoever is here, right before the first thing that is asked. */
type Meanwhile = (is: Login, apps: App[]) => Login;

/** The API as far as keys go, which notes what it was asked, refuses what the real one does, and can fail once. */
const api = (first: Login, failsAt?: string, apps: App[] = [wiki], meanwhile?: Meanwhile) => {
  let is = first;
  let fails = failsAt;
  let happens = meanwhile;
  const asked: string[] = [];
  const answers = async (what: string, next: () => Login) => {
    is = happens?.(is, apps) ?? is;
    happens = undefined;
    asked.push(what);
    if (fails === what) {
      fails = undefined;
      throw new Error(what);
    }
    is = next();
    return { value: is, version: undefined };
  };
  const refuse = (is: boolean, code: string) => {
    if (is) throw new ProblemError({ code, title: code, detail: "" });
  };
  const short = ({ id, title }: App) => ({ id, name: id, title });
  const of = {
    // One on each page, so that whoever reads the first alone is found out.
    get: async (path: string, _: object, query?: { after?: string }) => {
      if (path !== "/apps") return { value: is, version: undefined };
      const at = Number(query?.after ?? 0);
      return {
        value: { items: apps.slice(at, at + 1), next: at + 1 < apps.length ? `${at + 1}` : null },
      };
    },
    post: (
      path: string,
      { saml_key: id }: { saml_key: string },
      body?: { apps_stay?: boolean; app?: string },
    ) => {
      if (path === "/saml/keys") {
        return answers("make", () => {
          refuse(is.keys.length > 1, "saml_key_exists");
          return { ...is, keys: [...is.keys, key("b-made", "next")] };
        });
      }
      const whom = body?.app ?? (body?.apps_stay === true ? "new" : "every");
      return answers(`sign ${id} ${whom}`, () => {
        const signs = is.keys.find((one) => one.id === id);
        refuse(signs === undefined, "saml_key_not_found");
        const isActive = signs?.state === "active";
        const isWayOut = isActive && whom === "every" && is.keys.every((one) => !one.certificate);
        refuse(signs?.certificate === null && !isWayOut, "saml_key_closed");
        const isPast = signs !== undefined && isOver(signs);
        refuse(isPast && !(isActive && whom !== body?.app), "saml_key_over");
        const staying = is.apps_staying;
        if (body?.app !== undefined) {
          const others = staying.filter((one) => one.id !== whom);
          const app = apps.find((one) => one.id === whom) as App;
          return { ...is, apps_staying: isActive ? others : [...others, short(app)] };
        }
        if (isActive) return whom === "new" ? is : { ...is, apps_staying: [] };
        // Each stays with the one that it is answered with.
        const stays = apps.filter((one) => one.saml && !staying.some(({ id }) => id === one.id));
        return {
          ...is,
          keys: is.keys.map((one) => ({ ...one, state: one.id === id ? "active" : "former" })),
          apps_staying: whom === "new" ? stays.map(short) : [],
        };
      });
    },
    remove: (_: string, { saml_key: id }: { saml_key: string }) =>
      answers(`end ${id}`, () => {
        const isActive = is.keys.some((one) => one.id === id && one.state === "active");
        refuse(isActive || is.apps_staying.length > 0, "saml_key_signs");
        return { ...is, keys: is.keys.filter((one) => one.id !== id) };
      }),
  };
  const left = () => is.keys.map((one) => one.id);
  return { api: of as unknown as Api, asked, left };
};
const code = async (made: Promise<unknown>) =>
  made.then(
    () => "done",
    (thrown) => thrown.problem?.code ?? String(thrown),
  );

describe("a new one", () => {
  const one = key("a-one", "active");
  const told = { all: [wiki], stop: [wiki] };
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
    for (const stops of ["make", "sign b-made new", "sign b-made wiki", "end a-one"]) {
      const { api: it, asked } = api(login([one]), stops);
      await expect(leaveAtOnce(it, one, told)).rejects.toThrow();
      const got = await leaveAtOnce(it, one, told);
      expect(got.value.keys.map((each) => [each.id, each.state])).toEqual([["b-made", "active"]]);
      expect(asked.filter((what) => what === "make").length).toBe(stops === "make" ? 2 : 1);
      // Once it is gone there is nothing left to do.
      const before = asked.length;
      await leaveAtOnce(it, one, told);
      expect(asked.length).toBe(before);
    }
  });

  test("ends the one from before after those that stay went over, and never the one that signs", async () => {
    const old = key("a-one", "former");
    const { api: it, asked } = api(login([key("b-new", "active"), old], ["wiki"]));
    await leaveAtOnce(it, old, told);
    expect(asked).toEqual(["sign b-new wiki", "end a-one"]);
  });

  test("goes again as long as no app is on it, and not once one is", async () => {
    const [now, old] = [key("b-new", "active"), key("a-old", "former")];
    const begun = api(login([now, old], ["wiki"]));
    await takeAway(begun.api, now);
    expect(begun.asked).toEqual(["sign a-old new", "end b-new"]);
    const unused = api(login([key("a-old", "active"), key("b-new", "next")]));
    await takeAway(unused.api, now);
    expect(unused.asked).toEqual(["end b-new"]);
    // Somebody put one on it, or added one, since the page was read.
    for (const [is, apps] of [
      [login([now, old]), [wiki]],
      [login([now, old], ["wiki"]), [wiki, notes]],
      [login([key("a-old", "active"), key("b-new", "former")], ["wiki"]), [wiki, notes]],
    ] as const) {
      const { api: it, asked } = api(is, undefined, [...apps]);
      expect(await code(takeAway(it, now))).toBe("saml_apps_changed");
      expect(asked).toEqual([]);
    }
    // Somebody else has ended it: that is what was pressed for.
    const gone = api(login([key("a-old", "active")]));
    await takeAway(gone.api, now);
    expect(gone.asked).toEqual([]);
  });

  test("does not go when it is the one that is left, or the only one that opens", async () => {
    const [now, old] = [key("b-new", "active"), key("a-old", "former")];
    const next = key("b-new", "next");
    for (const [is, why] of [
      [login([now]), "saml_apps_changed"],
      [login([now, closed(old)], ["wiki"]), "saml_key_closed"],
      [login([closed(key("a-old", "active")), next]), "saml_key_closed"],
    ] as const) {
      const { api: it, asked } = api(is);
      expect(await code(takeAway(it, now))).toBe(why);
      expect(asked).toEqual([]);
    }
  });

  test("stays for an app that goes over to it at that very moment", async () => {
    const [now, old] = [key("b-new", "active"), key("a-old", "former")];
    const over: Meanwhile = (is) => ({ ...is, apps_staying: [] });
    const { api: it, left } = api(login([now, old], ["wiki"]), undefined, [wiki], over);
    expect(await code(takeAway(it, now))).toBe("saml_key_signs");
    expect(left()).toContain("b-new");
  });
});

describe("nothing is ended", () => {
  const [now, old] = [key("b-new", "active"), key("a-old", "former")];
  test("where an app would stop of which whoever pressed was not told", async () => {
    const all = [wiki, notes];
    for (const [is, told] of [
      // One was added.
      [login([key("a-old", "active")]), { all: [wiki], stop: [wiki] }],
      // One was put back to the old one.
      [login([now, old], ["wiki"]), { all, stop: [] }],
      [login([now, old], ["wiki", "notes"]), { all, stop: [wiki] }],
      // One was added with the new one, and stops by nothing: it is in no list that they read all the same.
      [login([now, old], ["wiki"]), { all: [wiki], stop: [wiki] }],
    ] as const) {
      const { api: it, asked } = api(is, undefined, all);
      let goes = 0;
      const left = leaveAtOnce(it, old, told, () => {
        goes += 1;
      });
      expect(await code(left)).toBe("saml_apps_changed");
      expect([asked, goes]).toEqual([[], 0]);
    }
    // Fewer than they were told of are no reason to ask again, and neither is an app without SAML.
    const chat = { ...app("chat"), saml: null };
    const { api: it, asked } = api(login([now, old], ["wiki"]), undefined, [...all, chat]);
    await leaveAtOnce(it, old, { all, stop: all });
    expect(asked).toEqual(["sign b-new wiki", "end a-old"]);
  });

  test("when an app that nobody was told of comes at that very moment", async () => {
    const ledger = app("ledger");
    const comes: Meanwhile = (is, apps) => {
      apps.push(ledger);
      return is;
    };
    const one = key("a-old", "active");
    const { api: it, asked, left } = api(login([one]), undefined, [wiki], comes);
    const told = { all: [wiki], stop: [wiki] };
    expect(await code(leaveAtOnce(it, one, told))).toBe("saml_key_signs");
    expect(asked).toEqual(["make", "sign b-made new", "sign b-made wiki", "end a-old"]);
    expect(left()).toEqual(["a-old", "b-made"]);
    // It is named, and then it goes too.
    await leaveAtOnce(it, one, { all: [wiki, ledger], stop: [ledger] });
    expect(left()).toEqual(["b-made"]);
  });

  test("when an app goes back to the old one at that very moment", async () => {
    const back: Meanwhile = (is) => ({
      ...is,
      apps_staying: [...is.apps_staying, { id: "notes", name: "notes", title: "notes" }],
    });
    const { api: it, left } = api(login([now, old], ["wiki"]), undefined, [wiki, notes], back);
    const told = { all: [wiki, notes], stop: [wiki] };
    expect(await code(leaveAtOnce(it, old, told))).toBe("saml_key_signs");
    expect(left()).toContain("a-old");
  });

  test("but for one that signs past its end, to which apps go at once", async () => {
    const past = { pem: "", fingerprint: "", ends_at: "2020-01-01T12:00:00Z" };
    const { api: it, asked } = api(login([{ ...now, certificate: past }, old], ["wiki"]));
    await leaveAtOnce(it, old, { all: [wiki], stop: [wiki] });
    expect(asked).toEqual(["sign b-new wiki", "sign b-new every", "end a-old"]);
  });

  test("and whoever pressed is told all the same where somebody else was quicker", async () => {
    const { api: it, asked } = api(login([now]));
    let goes = 0;
    await leaveAtOnce(it, old, { all: [wiki], stop: [wiki] }, () => {
      goes += 1;
    });
    expect([asked, goes]).toEqual([[], 1]);
  });

  test("where the other one does not open, which would be left alone", async () => {
    for (const keys of [
      [closed(now), old],
      [key("a-old", "active"), closed(key("b-new", "next"))],
    ]) {
      const { api: it, asked } = api(login(keys));
      const left = leaveAtOnce(it, old, { all: [wiki], stop: [wiki] });
      expect(await code(left)).toBe("saml_key_closed");
      expect(asked).toEqual([]);
    }
  });

  test("where it opens again, since the key ring was put back", async () => {
    for (const keys of [[key("a-old", "active")], [now, old], [now, closed(old)]]) {
      const { api: it, asked } = api(login(keys));
      const shut = keys.length === 1 ? [closed(old)] : [closed(now), closed(old)];
      expect(await code(endShut(it, shut, { all: [wiki], stop: [wiki] }))).toBe("saml_key_opens");
      expect(asked).toEqual([]);
    }
  });
});

describe("what does not open is ended", () => {
  const told = { all: [wiki, notes], stop: [wiki, notes] };
  const ends = async (keys: Key[], staying: string[], failsAt?: string) => {
    const made = api(login(keys, staying), failsAt, [wiki, notes]);
    const shut = keys.filter((one) => one.certificate === null);
    if (failsAt !== undefined) await expect(endShut(made.api, shut, told)).rejects.toThrow();
    await endShut(made.api, shut, told);
    return { asked: made.asked, left: made.left() };
  };
  const [old, now] = [closed(key("a-old", "active")), closed(key("b-new", "former"))];

  test("with both of them, whichever signs and whoever stays", async () => {
    for (const staying of [[], ["wiki"]]) {
      const { asked, left } = await ends([old, now], staying);
      const first = staying.length === 0 ? [] : ["sign a-old every"];
      expect(asked).toEqual([
        ...first,
        "end b-new",
        "make",
        "sign b-made new",
        "sign b-made wiki",
        "sign b-made notes",
        "end a-old",
      ]);
      expect(left).toEqual(["b-made"]);
    }
  });

  test("with both of them, when it stopped on the way", async () => {
    for (const stops of [
      "sign a-old every",
      "end b-new",
      "make",
      "sign b-made new",
      "sign b-made notes",
      "end a-old",
    ])
      expect((await ends([old, now], ["wiki"], stops)).left).toEqual(["b-made"]);
  });

  test("and never the other one, which opens", async () => {
    const [signs, before] = [key("b-new", "active"), key("a-old", "former")];
    expect(await ends([closed(signs), before], [])).toEqual({
      asked: ["sign a-old new", "sign a-old wiki", "sign a-old notes", "end b-new"],
      left: ["a-old"],
    });
    expect(await ends([signs, closed(before)], ["wiki"])).toEqual({
      asked: ["sign b-new wiki", "end a-old"],
      left: ["b-new"],
    });
    expect(await ends([signs, closed(before)], [])).toEqual({
      asked: ["end a-old"],
      left: ["b-new"],
    });
  });

  test("with the other one where that is past its end, which the API says", async () => {
    const ends = (ends_at: string, state: Key["state"]) => ({
      ...key("a-old", state),
      certificate: { pem: "", fingerprint: "", ends_at },
    });
    const past = "2020-01-01T12:00:00Z";
    const signs = closed(key("b-new", "active"));
    const run = async (beside: Key, isBoth: boolean) => {
      const made = api(login([signs, beside]), undefined, [wiki, notes]);
      const said = await code(endShut(made.api, [signs], told, isBoth));
      return [said, made.left()];
    };
    expect(await run(ends(past, "former"), true)).toEqual(["done", ["b-made"]]);
    // It was not the API that said so, or an app came that nobody was told of: then nothing is ended.
    for (const [failsAt, all, said] of [
      ["sign a-old new", told.all, "Error: sign a-old new"],
      [undefined, [wiki], "saml_apps_changed"],
    ] as const) {
      const made = api(login([signs, ends(past, "former")]), failsAt, [wiki, notes]);
      const ended = endShut(made.api, [signs], { all, stop: all }, true);
      expect(await code(ended)).toBe(said);
      expect(made.asked).toEqual(failsAt === undefined ? [] : [failsAt]);
    }
    // Nobody was told that both go.
    expect(await run(ends(past, "former"), false)).toEqual(["saml_key_over", ["b-new", "a-old"]]);
    // The clock of whoever is here was wrong: it is good, so it stays.
    expect(await run(ends("2099-01-01T12:00:00Z", "former"), true)).toEqual(["done", ["a-old"]]);
  });

  test("and not where an app would stop of which nobody was told", async () => {
    for (const [keys, staying, shut] of [
      [[old, now], ["wiki"], [old, now]],
      [[key("b-new", "active"), closed(key("a-old", "former"))], ["wiki"], [old]],
    ] as const) {
      const { api: it, asked } = api(login([...keys], [...staying]), undefined, [wiki, notes]);
      expect(await code(endShut(it, shut, { all: [wiki, notes], stop: [notes] }))).toBe(
        "saml_apps_changed",
      );
      expect(asked).toEqual([]);
    }
  });

  test("and not a second one that does not open, which nobody was told of", async () => {
    const { api: it, asked } = api(login([old, now]), undefined, [wiki, notes]);
    expect(await code(endShut(it, [old], told))).toBe("saml_key_closed");
    expect(asked).toEqual([]);
  });

  test("and nothing where it is gone already", async () => {
    const { api: it, asked } = api(login([key("c-other", "active")]), undefined, [wiki, notes]);
    await endShut(it, [old, now], told);
    expect(asked).toEqual([]);
  });
});
