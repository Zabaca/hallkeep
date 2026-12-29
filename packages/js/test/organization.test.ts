// Several customers of one app: at which one somebody is, what they may do there, and all by which one
// customer's could show at another's.

import { describe, expect, test } from "bun:test";
import { createHallkeep, HallkeepError, memoryStore, type Store, tokenCheck, tokenWho } from "../src/index.ts";
import { APP, CLIENT, HARBOR, ISSUER, LAKESIDE, PERSON, ROLES, setUp, sign } from "./fake.ts";

const wrongPlace = { name: "HallkeepError", code: "organization", status: 409 };

async function signedIn(organization = LAKESIDE.id) {
  const one = setUp();
  await one.signIn("/", organization);
  return one;
}

describe("a session is at one organization", () => {
  test("it says which, and the roles there", async () => {
    for (const [at, role] of [[LAKESIDE, "editor"], [HARBOR, "reader"]] as const) {
      const session = (await (await signedIn(at.id)).session())!;
      expect(session.organization).toEqual(at);
      expect(session.roles).toEqual([role]);
      expect([session.hasRole("editor"), session.hasRole("reader")]).toEqual([role === "editor", role === "reader"]);
      // Alike at both, which is why it is not enough to find what is theirs.
      expect(session.person.sub).toBe(PERSON.sub);
    }
  });

  test("a page or a form about another one is refused, and Hallkeep is not asked", async () => {
    const one = await signedIn();
    for (const ask of [one.app.session, one.app.refresh]) {
      for (const organization of [HARBOR.id, "", "lakeside-bakery", `${LAKESIDE.id} `, "undefined"]) {
        await expect(ask(one.browser.request("/"), { organization })).rejects.toMatchObject(wrongPlace);
      }
    }
    expect(one.fake.refreshes).toBe(0);
    for (const organization of [LAKESIDE.id, LAKESIDE.id.toUpperCase()]) {
      expect(await one.app.session(one.browser.request("/"), { organization })).not.toBeNull();
    }
  });

  test("somebody who is not signed in is not signed in, whatever is asked for", async () => {
    const one = setUp();
    expect(await one.app.session(one.browser.request("/"), { organization: HARBOR.id })).toBeNull();
  });

  test("the access token is there, and does not go along when the session is copied", async () => {
    const session = (await (await signedIn()).session())!;
    expect(session.accessToken.split(".")).toHaveLength(3);
    for (const copy of [JSON.stringify(session), JSON.stringify({ ...session }), JSON.stringify(Object.entries(session))]) {
      expect(copy).toContain("Lakeside Bakery");
      expect(copy).not.toContain("accessToken");
      expect(copy).not.toContain(session.accessToken);
    }
  });
});

test("an organization that is asked for and is not there is an error, and not a sign-in at any", async () => {
  const one = setUp();
  const request = one.browser.request("/");
  const token = await sign("at+jwt", { sid: "any" });
  for (const nothing of [undefined, null] as unknown as string[]) {
    const at = { organization: nothing };
    const asks = [
      () => one.app.session(request, at),
      () => one.app.refresh(request, at),
      () => one.app.check(token, at),
      () => one.app.who(token, at),
    ];
    for (const ask of asks) {
      const error = await ask().then(
        () => undefined,
        (error) => error,
      );
      expect(error).toBeInstanceOf(HallkeepError);
      expect(error.code).toBe("settings");
      expect(one.logged.pop()).toContain(`at the organization ${nothing}`);
    }
  }
});

describe("roles", () => {
  test("one that the app does not name is given to nobody, and asking for it is an error", async () => {
    const one = setUp();
    one.fake.roles[LAKESIDE.id] = ["owner", "reader"];
    await one.signIn();
    const session = (await one.session())!;
    expect(session.roles).toEqual(["reader"]);
    // @ts-expect-error The app names no such role.
    expect(() => session.hasRole("owner")).toThrow("app-role list");
    // @ts-expect-error A letter too few.
    expect(() => session.hasRole("edito")).toThrow(HallkeepError);
  });

  test("an app that names none has none", async () => {
    const one = await signedIn();
    const { roles: _, ...options } = one.options;
    const session = (await createHallkeep(options).session(one.browser.request("/")))!;
    expect(session.roles).toEqual([]);
    // @ts-expect-error There is no role to ask for.
    expect(() => session.hasRole("editor")).toThrow(HallkeepError);
  });

  test("whoever has none is not taken for anything", async () => {
    for (const roles of [[], undefined, "editor", { editor: true }, null]) {
      const one = setUp();
      one.fake.userinfo = { roles };
      await one.signIn();
      const session = (await one.session())!;
      expect([roles, session.roles, session.hasRole("editor")]).toEqual([roles, [], false]);
    }
  });

  test("one that was taken away is gone with the next answer, and one that was given is there", async () => {
    const one = await signedIn();
    one.fake.roles[LAKESIDE.id] = ["reader"];
    const now = (await one.app.refresh(one.browser.request("/")))!;
    expect([now.hasRole("editor"), now.hasRole("reader")]).toEqual([false, true]);
    expect((await one.session())!.roles).toEqual(["reader"]);
  });

  test("when Hallkeep does not say whether they still have it, nobody gets the old answer", async () => {
    const one = setUp();
    one.fake.holds = 20;
    await one.signIn();
    one.fake.down = 503;
    await expect(one.session()).rejects.toMatchObject({ code: "unavailable" });
  });
});

describe("an answer about another organization", () => {
  test("than the app asked for signs nobody in, and is given back", async () => {
    const one = setUp();
    one.fake.passesOver = true;
    const back = await one.signIn("/", HARBOR.id);
    expect(back.status).toBe(400);
    expect(await one.session()).toBeNull();
    expect(one.fake.givenBack).toHaveLength(1);
  });

  test("at userinfo than in the ID token signs nobody in", async () => {
    for (const organization of [HARBOR, undefined, {}, { id: 7 }, "x"]) {
      const one = setUp();
      one.fake.userinfo = { organization };
      expect((await one.signIn()).status).toBe(400);
      expect(await one.session()).toBeNull();
    }
  });

  test("and one about none is no Hallkeep that this can work with", async () => {
    for (const organization of [undefined, null, {}, { id: "" }]) {
      const one = setUp();
      one.fake.idToken = { organization };
      expect((await one.signIn()).status).toBe(500);
      expect(one.logged.join()).toContain("names no organization");
      expect(await one.session()).toBeNull();
    }
  });

  test("at a refresh ends the sign-in", async () => {
    for (const lies of [
      (one: ReturnType<typeof setUp>) => (one.fake.idToken = { organization: HARBOR }),
      (one: ReturnType<typeof setUp>) => (one.fake.userinfo = { organization: HARBOR }),
      (one: ReturnType<typeof setUp>) => (one.fake.userinfo = { organization: undefined }),
      (one: ReturnType<typeof setUp>) => (one.fake.idToken = { sub: "person-2" }),
    ]) {
      const one = await signedIn();
      lies(one);
      await expect(one.app.refresh(one.browser.request("/"))).rejects.toMatchObject({ code: "sign_in" });
      expect(await one.session()).toBeNull();
      expect(one.fake.givenBack).toHaveLength(1);
    }
  });
});

describe("going over to another organization", () => {
  test("in one tab turns the other tab's form away", async () => {
    const one = await signedIn();
    // The tab with a page of Lakeside Bakery is open while they go over in another.
    const back = await one.change({ organization: HARBOR.id, return_to: "/o/harbor" });
    expect((await one.finish(one.fake.authorize(back.headers.get("location")!))).headers.get("location")).toBe(`${APP}/o/harbor`);
    const form = one.browser.request("/notes", { method: "POST" });
    await expect(one.app.session(form, { organization: LAKESIDE.id })).rejects.toMatchObject(wrongPlace);
    expect((await one.app.session(form, { organization: HARBOR.id }))!.roles).toEqual(["reader"]);
  });

  test("asks Hallkeep for that one, or has Hallkeep ask them", async () => {
    const one = await signedIn();
    const named = new URL((await one.change({ organization: HARBOR.id })).headers.get("location")!);
    expect(named.searchParams.get("organization")).toBe(HARBOR.id);
    const open = new URL((await one.change({})).headers.get("location")!);
    expect(open.searchParams.has("organization")).toBe(false);
  });

  test("leaves them where they are until they are back, and ends that sign-in then", async () => {
    const one = await signedIn();
    const before = one.browser.request("/");
    const to = (await one.change({ organization: HARBOR.id })).headers.get("location")!;
    expect((await one.session())!.organization.id).toBe(LAKESIDE.id);
    const refused = one.fake.authorize(to);
    refused.searchParams.delete("code");
    refused.searchParams.set("error", "access_denied");
    expect((await one.finish(refused)).status).toBe(400);
    expect((await one.session())!.organization.id).toBe(LAKESIDE.id);
    expect(one.fake.givenBack).toEqual([]);

    await one.finish(one.fake.authorize((await one.change({ organization: HARBOR.id })).headers.get("location")!));
    expect(one.fake.givenBack).toHaveLength(1);
    // Also for a copy of the cookie.
    expect(await one.app.session(before)).toBeNull();
    expect((await one.app.refresh(one.browser.request("/")))!.organization.id).toBe(HARBOR.id);
  });

  test("works when Hallkeep does not take the earlier sign-in back", async () => {
    const one = await signedIn();
    const fetch = (async (u: string, i: RequestInit) =>
      String(u).endsWith("/oauth/revoke") ? new Response("down", { status: 502 }) : one.fake.fetch(u, i)) as typeof globalThis.fetch;
    const app = createHallkeep({ ...one.options, fetch });
    const to = await app.handle(one.browser.request(app.switchPath, { method: "POST", body: new URLSearchParams({ organization: HARBOR.id }) }));
    one.browser.take(to!);
    const back = await app.handle(one.browser.request(one.fake.authorize(to!.headers.get("location")!).href));
    expect(back!.status).toBe(303);
  });

  test("is done by no other site, and by no link", async () => {
    const one = await signedIn();
    const fields = { organization: HARBOR.id };
    for (const headers of [
      { "sec-fetch-site": "cross-site" },
      { "sec-fetch-site": "same-site" },
      { origin: "https://other.example.com" },
      { origin: "null" },
    ]) {
      expect((await one.change(fields, headers)).status).toBe(403);
    }
    expect((await one.handle(one.browser.request(`${one.app.switchPath}?organization=${HARBOR.id}`))).status).toBe(405);
    for (const path of [one.app.signInPath("/notes", fields), one.app.signUpPath("/notes", fields)]) {
      const page = await one.handle(one.browser.request(path));
      expect(page.status).toBe(409);
      expect(page.headers.get("content-security-policy")).toContain("frame-ancestors 'none'");
      const body = await page.text();
      // The button that does it, which only they press.
      expect(body).toContain(`<form method="post" action="/auth/switch">`);
      expect(body).toContain(`name="organization" value="${HARBOR.id}"`);
      expect(body).toContain('name="return_to" value="/notes"');
      expect(body).toContain("Lakeside Bakery, where you are now");
    }
    expect((await one.session())!.organization.id).toBe(LAKESIDE.id);
  });
});

describe("a link", () => {
  test("to sign in at an organization asks for that one", async () => {
    const one = setUp();
    const to = new URL(await one.begin("/", HARBOR.id));
    expect(to.searchParams.get("organization")).toBe(HARBOR.id);
    expect(to.searchParams.has("prompt")).toBe(false);
    await one.finish(one.fake.authorize(to.href));
    expect((await one.session())!.organization).toEqual(HARBOR);
    // Again at the same one is an ordinary sign-in.
    expect((await one.handle(one.browser.request(one.app.signInPath("/", { organization: HARBOR.id })))).status).toBe(303);
  });

  test("to sign up says so to Hallkeep", async () => {
    const one = setUp();
    const to = new URL((await one.handle(one.browser.request(one.app.signUpPath("/welcome")))).headers.get("location")!);
    expect(to.searchParams.get("prompt")).toBe("create");
    expect((await one.finish(one.fake.authorize(to.href))).headers.get("location")).toBe(`${APP}/welcome`);
  });

  test("with something that is no id goes nowhere", async () => {
    const one = setUp();
    for (const organization of ["", "harbor-books", `${HARBOR.id}&prompt=none`, "x".repeat(5000)]) {
      const page = await one.handle(one.browser.request(one.app.signInPath("/", { organization })));
      expect([page.status, page.headers.getSetCookie()]).toEqual([400, []]);
    }
  });

  test("back to a long path fits into a cookie, and to one that is too long goes to the front page", async () => {
    const path = (letters: number) => `/${"a".repeat(letters - 1)}`;
    for (const [asked, back] of [[path(2000), path(2000)], [path(2001), "/"], [`/${"é".repeat(1500)}`, "/"], [`/#${"\\".repeat(1998)}`, "/"]] as const) {
      const one = setUp();
      const begun = await one.app.handle(one.browser.request(one.app.signInPath(asked, { organization: HARBOR.id })));
      for (const line of begun!.headers.getSetCookie()) expect(line.length).toBeLessThan(4096);
      one.browser.take(begun!);
      const done = await one.finish(one.fake.authorize(begun!.headers.get("location")!));
      expect(done.headers.get("location")).toBe(`${APP}${back}`);
    }
  });
});

describe("the page that says what went wrong", () => {
  test("goes back to the page that was asked for, and to none that a form was sent to", async () => {
    const one = await signedIn(HARBOR.id);
    const ask = (request: Request) =>
      one.app.session(request, { organization: LAKESIDE.id }).then(
        () => "",
        (error: HallkeepError) => one.app.problem(error, request).text(),
      );
    const page = await ask(one.browser.request('/o/x"><script>?a=1&b=2'));
    expect(page).toContain('value="/o/x%22%3E%3Cscript%3E?a=1&amp;b=2"');
    // Another organization wrote its title.
    expect(page).toContain("Harbor &lt;Books&gt;");
    expect(page).not.toContain("<script>");
    expect(page).toContain("opens <b>/o/x%22%3E%3Cscript%3E?a=1&amp;b=2</b>.");
    expect(page).not.toContain("not sent again");
    expect(page).toContain("<main><h1>You are at another organization</h1>");
    const form = await ask(one.browser.request("/notes", { method: "POST" }));
    expect(form).toContain('name="return_to" value="/"');
    expect(form).toContain("opens the front page. What you sent is not sent again.");
  });

  test("and the answer for an API have no words about the settings", async () => {
    const error = new HallkeepError("settings", "The issuer is wrong.");
    const one = setUp();
    expect(await one.app.problem(error, one.browser.request("/")).text()).not.toContain("issuer");
    expect(await error.response().text()).not.toContain("issuer");
  });
});

describe("a token in an API", () => {
  const send = (token: string) => new Request("https://api.example.com/", { headers: { authorization: `Bearer ${token}` } });

  test("says of which organization it is, and is good for no other", async () => {
    const check = tokenCheck({ issuer: ISSUER, clientId: CLIENT, fetch: setUp().fake.fetch });
    const token = await sign("at+jwt", { organization: { id: HARBOR.id } });
    expect((await check(send(token))).organization).toEqual({ id: HARBOR.id });
    expect(await check(send(token), { organization: HARBOR.id })).toMatchObject({ sub: PERSON.sub });
    for (const organization of [LAKESIDE.id, "", "harbor-books"]) {
      await expect(check(send(token), { organization })).rejects.toMatchObject(wrongPlace);
    }
  });

  test("that names no organization is refused", async () => {
    const check = tokenCheck({ issuer: ISSUER, clientId: CLIENT, fetch: setUp().fake.fetch });
    for (const organization of [undefined, {}, { id: 7 }, LAKESIDE.id]) {
      await expect(check(send(await sign("at+jwt", { organization })))).rejects.toMatchObject({ code: "token", status: 401 });
    }
  });

  test("is asked about, and what comes is so now", async () => {
    const one = await signedIn();
    const token = (await one.session())!.accessToken;
    one.fake.roles[LAKESIDE.id] = ["reader"];
    const who = await one.app.who(send(token), { organization: LAKESIDE.id });
    expect(who).toMatchObject({ person: { name: "Robin Vega" }, organization: LAKESIDE, roles: ["reader"] });
    expect(who.hasRole("editor")).toBe(false);
    await expect(one.app.who(send(token), { organization: HARBOR.id })).rejects.toMatchObject(wrongPlace);

    one.fake.userinfo = { organization: HARBOR };
    await expect(one.app.who(send(token))).rejects.toMatchObject({ code: "token" });
    one.fake.userinfo = {};
    one.fake.end();
    // It is good by itself until it ends. Hallkeep knows better.
    expect(await one.app.check(send(token))).toMatchObject({ sub: PERSON.sub });
    await expect(one.app.who(send(token))).rejects.toMatchObject({ code: "token", status: 401 });
  });

  test("of another app is not asked about", async () => {
    let asked = 0;
    const { fake } = setUp();
    const fetch = (async (u: string, i: RequestInit) => {
      if (String(u).endsWith("/oauth/userinfo")) asked++;
      return fake.fetch(u, i);
    }) as typeof globalThis.fetch;
    const who = tokenWho({ issuer: ISSUER, clientId: CLIENT, roles: ROLES, fetch });
    await expect(who(send(await sign("at+jwt", { aud: "app-two" })))).rejects.toMatchObject({ code: "token" });
    expect(asked).toBe(0);
  });

  test("is not known when Hallkeep does not answer", async () => {
    const one = await signedIn();
    const token = (await one.session())!.accessToken;
    const fetch = (async (u: string, i: RequestInit) =>
      String(u).endsWith("/oauth/userinfo") ? new Response("down", { status: 502 }) : one.fake.fetch(u, i)) as typeof globalThis.fetch;
    const who = tokenWho({ issuer: ISSUER, clientId: CLIENT, roles: ROLES, fetch });
    await expect(who(send(token))).rejects.toMatchObject({ code: "unavailable", status: 503 });
  });
});

describe("a store", () => {
  /** Gives what was written before the last time, as one that is behind does. */
  function behind(isBehind: () => boolean): Store {
    const now = memoryStore();
    const before = new Map<string, string>();
    return {
      async get(key) {
        return isBehind() && key.includes(":signed-in:") ? before.get(key) : now.get(key);
      },
      async set(key, value, seconds) {
        const was = await now.get(key);
        if (was) before.set(key, was);
        await now.set(key, value, seconds);
      },
      delete: now.delete,
    };
  }

  test("that is behind is told of in the log, at the sign-in and at a refresh", async () => {
    let isBehind = true;
    const one = setUp({ store: behind(() => isBehind) });
    expect((await one.signIn()).status).toBe(500);
    expect(one.logged.join()).toContain("Workers KV does not");

    isBehind = false;
    await one.signIn();
    one.logged.length = 0;
    const store = one.options.store;
    // It falls behind once the new token is written.
    const app = createHallkeep({
      ...one.options,
      store: {
        ...store,
        async set(key, value, seconds) {
          await store.set(key, value, seconds);
          isBehind = true;
        },
      },
    });
    await expect(app.refresh(one.browser.request("/"))).rejects.toMatchObject({ code: "settings" });
    expect(one.logged).toHaveLength(1);
  });

  test("in which another process went on meanwhile keeps what that one wrote", async () => {
    const one = await signedIn();
    const request = one.browser.request("/");
    let isFirst = true;
    const other = createHallkeep(one.options);
    const fetch = (async (u: string, i: RequestInit) => {
      if (String(u).endsWith("/oauth/userinfo") && isFirst) {
        isFirst = false;
        await other.refresh(request);
      }
      return one.fake.fetch(u, i);
    }) as typeof globalThis.fetch;
    expect(await createHallkeep({ ...one.options, fetch }).refresh(request)).not.toBeNull();
    // The token that was used up is not back: the stand-in ends a sign-in at the first that comes again.
    expect(await one.app.refresh(request)).not.toBeNull();
    expect(one.fake.refreshes).toBe(3);
  });
});

test("a sign-out that Hallkeep tells of while its keys cannot be read is asked for again", async () => {
  const one = await signedIn();
  const app = createHallkeep(one.options);
  const sid = JSON.parse(atob((await one.session())!.accessToken.split(".")[1]!.replaceAll("-", "+").replaceAll("_", "/"))).sid;
  const token = await sign("logout+jwt", { sid, events: { "http://schemas.openid.net/event/backchannel-logout": {} } });
  const told = () => app.handle(new Request(`${APP}/auth/backchannel`, { method: "POST", body: new URLSearchParams({ logout_token: token }) }));
  one.fake.keysAreDown = true;
  expect((await told())!.status).toBe(503);
  expect(await one.session()).not.toBeNull();
  one.fake.keysAreDown = false;
  expect((await told())!.status).toBe(200);
  expect(await one.session()).toBeNull();
});
