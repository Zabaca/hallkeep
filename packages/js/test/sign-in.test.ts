import { describe, expect, test } from "bun:test";
import { createHallkeep, HallkeepError } from "../src/index.ts";
import { memoryStore, type Store } from "../src/store.ts";
import { APP, Browser, CLIENT, ISSUER, PERSON, SECRET, setUp } from "./fake.ts";

const person = { sub: PERSON.sub, name: PERSON.name, email: PERSON.email, emailVerified: true };

describe("signing in", () => {
  test("somebody signs in and is known", async () => {
    const { signIn, session } = setUp();
    const back = await signIn("/reports?year=2026#top");
    expect(back.status).toBe(303);
    expect(back.headers.get("location")).toBe(`${APP}/reports?year=2026#top`);
    expect((await session())?.person).toEqual(person);
  });

  test("the request always has PKCE with S256, a state and a nonce, and asks to be signed in for longer", async () => {
    const { begin } = setUp();
    const asked = new URL(await begin()).searchParams;
    expect(asked.get("code_challenge_method")).toBe("S256");
    for (const name of ["code_challenge", "state", "nonce"]) expect(asked.get(name)!.length).toBeGreaterThanOrEqual(43);
    expect(asked.get("redirect_uri")).toBe(`${APP}/auth/callback`);
    expect(asked.get("scope")).toBe("openid profile email roles offline_access");
  });

  test("the cookies are read by no script, go over https only and hold nothing that can be read", async () => {
    const { app, browser, fake, begin } = setUp();
    const to = await begin();
    const [begun] = [...browser.jar.keys()];
    expect(begun).toStartWith("__Host-hallkeep-appone-begin-");
    const response = (await app.handle(browser.request(fake.authorize(to).href)))!;
    const cookie = response.headers.getSetCookie().find((line) => line.startsWith("__Host-hallkeep-appone="))!;
    for (const part of ["Path=/", "HttpOnly", "Secure", "SameSite=Lax"]) expect(cookie.split("; ")).toContain(part);
    // Sealed: five parts, the second empty, and no id or token in it.
    const value = cookie.split("; ")[0]!.split("=")[1]!;
    expect(value.split(".")).toHaveLength(5);
    expect(value.split(".")[1]).toBe("");
    expect(value).not.toContain("person");
  });

  test("two tabs that sign in at once do not end each other", async () => {
    const { begin, fake, finish, session } = setUp();
    const first = await begin("/one");
    const second = await begin("/two");
    expect((await finish(fake.authorize(first))).headers.get("location")).toBe(`${APP}/one`);
    expect((await finish(fake.authorize(second))).headers.get("location")).toBe(`${APP}/two`);
    expect(await session()).not.toBeNull();
  });

  test("many sign-ins that were never finished leave ten cookies", async () => {
    const { begin, browser } = setUp();
    for (let i = 0; i < 25; i++) {
      await begin();
      await Bun.sleep(2);
    }
    expect(browser.jar.size).toBe(10);
  });

  test("an answer in a browser that did not begin is refused", async () => {
    const { app, begin, fake } = setUp();
    const back = fake.authorize(await begin());
    const elsewhere = new Browser();
    const response = (await app.handle(elsewhere.request(back.href)))!;
    expect(response.status).toBe(400);
    expect(response.headers.getSetCookie()).toEqual([]);
  });

  test("an answer with another state is refused, also with the start of the right one", async () => {
    const { begin, fake, finish, session } = setUp();
    const back = fake.authorize(await begin());
    back.searchParams.set("state", `${back.searchParams.get("state")}x`);
    expect((await finish(back)).status).toBe(400);
    expect(await session()).toBeNull();
  });

  test("the same answer twice goes to the app", async () => {
    const { begin, fake, finish } = setUp();
    const back = fake.authorize(await begin());
    await finish(back);
    const again = await finish(back);
    expect(again.status).toBe(303);
    expect(again.headers.get("location")).toBe(`${APP}/`);
  });

  for (const [what, wrong] of [
    ["another app", { aud: "app-two" }],
    ["another issuer", { iss: "https://other.example.com" }],
    ["one that has ended", { exp: Math.floor(Date.now() / 1000) - 120 }],
    ["another sign-in", { nonce: "another" }],
  ] as const) {
    test(`an ID token for ${what} is refused`, async () => {
      const { fake, signIn, session } = setUp();
      fake.idToken = wrong;
      expect((await signIn()).status).toBe(400);
      expect(await session()).toBeNull();
    });
  }

  test("an ID token that Hallkeep did not sign is refused", async () => {
    const { fake, signIn, session } = setUp();
    fake.forges = true;
    expect((await signIn()).status).toBe(400);
    expect(await session()).toBeNull();
  });

  test("an answer that names another issuer, or none, is refused", async () => {
    for (const iss of ["https://other.example.com", undefined]) {
      const { begin, fake, finish, session } = setUp();
      const back = fake.authorize(await begin());
      if (iss) back.searchParams.set("iss", iss);
      else back.searchParams.delete("iss");
      expect((await finish(back)).status).not.toBe(303);
      expect(await session()).toBeNull();
    }
  });

  test("a visitor does not wait for what another's request began", async () => {
    const one = setUp();
    let asked = 0;
    // The first request has ended: what it asked never comes.
    const fetch = (async (u: string, i: RequestInit) =>
      String(u).includes("/.well-known/") && ++asked === 1 ? new Promise<Response>(() => {}) : one.fake.fetch(u, i)) as typeof globalThis.fetch;
    const app = createHallkeep({ ...one.options, fetch });
    void app.handle(one.browser.request("/auth/sign-in"));
    while (asked === 0) await Bun.sleep(1);
    expect((await app.handle(one.browser.request("/auth/sign-in")))?.status).toBe(303);
  });

  test("the issuer is held letter for letter against what Hallkeep says", async () => {
    for (const says of [`${ISSUER}/`, "https://LOGIN.example.com"]) {
      const { app, fake, browser, logged } = setUp();
      fake.issuerSays = says;
      const response = (await app.handle(browser.request("/auth/sign-in")))!;
      expect(response.status).toBe(500);
      // For whoever runs the app, and not for whoever visits it.
      const body = await response.text();
      expect(body).toContain("Whoever runs it finds out why in its log");
      expect(body).not.toContain("issuer");
      expect(logged.join()).toContain("Give exactly that as the issuer");
    }
  });

  test("an app that Hallkeep gives no refresh token is told what to turn on", async () => {
    const { fake, signIn, session, logged } = setUp();
    fake.givesRefresh = false;
    const response = await signIn();
    expect(response.status).toBe(500);
    expect(logged).toHaveLength(1);
    expect(logged[0]).toContain("--offline-access true");
    expect(await response.text()).not.toContain("offline");
    expect(await session()).toBeNull();
  });

  test("what Hallkeep says of a refusal is shown as text", async () => {
    const { begin, fake, finish } = setUp();
    const back = fake.authorize(await begin());
    back.searchParams.delete("code");
    back.searchParams.set("error", "access_denied");
    back.searchParams.set("error_description", "<script>x</script>");
    const body = await (await finish(back)).text();
    expect(body).toContain("&lt;script&gt;");
    expect(body).not.toContain("<script>");
  });

  test("after signing in nobody is led to an address that the app did not name", async () => {
    const hostile = [
      "https://other.example.com/steal",
      "//other.example.com/steal",
      // These name a site and give no name, which no URL can be made of.
      "//",
      "///",
      "/\\",
      "/\\other.example.com/steal",
      "\\\\other.example.com/steal",
      "/\t/other.example.com/steal",
      "/.//other.example.com",
      "/%2e//other.example.com",
      "javascript:alert(1)",
      "@other.example.com",
    ];
    for (const returnTo of hostile) {
      const { signIn } = setUp();
      const to = (await signIn(returnTo)).headers.get("location");
      expect([returnTo, to]).toEqual([returnTo, `${APP}/`]);
    }
  });

  test("the session cookie counts only as it was sealed, with this secret", async () => {
    const one = setUp();
    await one.signIn();
    const [name, value] = [...one.browser.jar].find(([name]) => name === "__Host-hallkeep-appone")!;
    const other = createHallkeep({ ...one.options, secret: SECRET.split("").reverse().join("") });
    expect(await other.session(one.browser.request("/"))).toBeNull();
    one.browser.jar.set(name, `${value.slice(0, -4)}${value.endsWith("AAAA") ? "BBBB" : "AAAA"}`);
    expect(await one.session()).toBeNull();
  });

  test("a sign-in that was moved in the store counts for nobody", async () => {
    const kept = new Map<string, string>();
    const store = {
      get: async (key: string) => kept.get(key),
      set: async (key: string, value: string) => void kept.set(key, value),
      delete: async (key: string) => void kept.delete(key),
    };
    const mine = setUp({ store });
    await mine.signIn();
    const [myKey] = [...kept.keys()];
    const theirs = setUp({ store });
    await theirs.signIn();
    const theirKey = [...kept.keys()].find((key) => key !== myKey)!;
    kept.set(myKey!, kept.get(theirKey)!);
    expect(await mine.session()).toBeNull();
  });

  test("what does not fit is said when the app starts", () => {
    const options = { issuer: ISSUER, clientId: CLIENT, clientSecret: "s", url: APP, secret: SECRET, store: memoryStore() };
    const wrong = [
      { issuer: "http://login.example.com" },
      { url: "http://app.example.com" },
      { url: `${APP}/sub` },
      { secret: "too short" },
      { secret: btoa("x".repeat(31)) },
      { clientSecret: "" },
      // Long enough, and anybody's to guess.
      { secret: btoa("x".repeat(32)) },
      { secret: "a".repeat(43) },
      { path: "login" },
      { path: "//login.example.com" },
      { afterSignOut: "https://www.example.com/" },
      { afterSignOut: "/\\\\www.example.com" },
      { store: { ...memoryStore(), delete: undefined } as unknown as Store },
    ];
    for (const one of wrong) expect(() => createHallkeep({ ...options, ...one })).toThrow(HallkeepError);
    createHallkeep({ ...options, issuer: "http://localhost:8080", url: "http://127.0.0.1:3000" });
  });
});
