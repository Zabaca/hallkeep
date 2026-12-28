// What comes after signing in: refresh, both ways of signing out, and the check of a token.

import { describe, expect, test } from "bun:test";
import { inspect } from "node:util";
import { createHallkeep, HallkeepError, memoryStore, type Store, tokenCheck } from "../src/index.ts";
import { APP, CLIENT, forged, ISSUER, PERSON, setUp, sign } from "./fake.ts";

/** A promise and the means to keep it. */
function gate() {
  let open!: () => void;
  const wait = new Promise<void>((done) => (open = done));
  return { wait, open };
}

/** A store that waits before it writes a sign-in, when it is told to. */
function slow() {
  const under = memoryStore();
  const held: { wait?: Promise<void> | undefined; asked?: () => void } = {};
  const store: Store = {
    get: under.get,
    delete: under.delete,
    async set(key, value, seconds) {
      if (held.wait && key.includes(":signed-in:")) {
        held.asked?.();
        await held.wait;
      }
      await under.set(key, value, seconds);
    },
  };
  return { store, held };
}

async function signedIn() {
  const one = setUp();
  await one.signIn();
  return one;
}

describe("refresh", () => {
  test("an access token that is about to end is replaced", async () => {
    const one = setUp();
    one.fake.holds = 20;
    await one.signIn();
    const session = await one.session();
    expect(one.fake.refreshes).toBe(1);
    expect(session?.person.sub).toBe(PERSON.sub);
  });

  test("one that holds is not", async () => {
    const one = await signedIn();
    await one.session();
    expect(one.fake.refreshes).toBe(0);
  });

  test("two refreshes at once sign nobody out", async () => {
    const one = await signedIn();
    const both = await Promise.all([one.app.refresh(one.browser.request("/")), one.app.refresh(one.browser.request("/"))]);
    expect(both.map((session) => session?.person.sub)).toEqual([PERSON.sub, PERSON.sub]);
    expect(one.fake.refreshes).toBe(1);
    // The stand-in ends a sign-in at the first token that comes again.
    expect(await one.app.refresh(one.browser.request("/"))).not.toBeNull();
  });

  test("each refresh uses the token of the one before", async () => {
    const one = await signedIn();
    for (let i = 0; i < 3; i++) expect(await one.app.refresh(one.browser.request("/"))).not.toBeNull();
    expect(one.fake.refreshes).toBe(3);
  });

  const lossy: [string, () => Response | Promise<Response>][] = [
    ["comes too late", () => Promise.reject(new DOMException("late", "TimeoutError"))],
    ["is cut off by the network", () => Promise.reject(new TypeError("fetch failed"))],
    ["ends with an error of the runtime's own", () => Promise.reject(new Error("Network connection lost."))],
    ["breaks off halfway", () => new Response('{"access_token":"ey', { headers: { "content-type": "application/json" } })],
    ["is a proxy's error", () => new Response("<h1>Bad Gateway</h1>", { status: 502, headers: { "content-type": "text/html" } })],
    ["is Hallkeep's own error", () => Response.json({ error: "temporarily_unavailable" }, { status: 503 })],
  ];
  for (const [how, answer] of lossy) {
    test(`a refresh whose answer ${how} is asked again`, async () => {
      const one = await signedIn();
      let asked = 0;
      const fetch = (async (u: string, i: RequestInit) => {
        if (String(u).endsWith("/oauth/token") && ++asked === 1) return answer();
        return one.fake.fetch(u, i);
      }) as typeof globalThis.fetch;
      const app = createHallkeep({ ...one.options, fetch });
      expect(await app.refresh(one.browser.request("/"))).not.toBeNull();
      expect(asked).toBe(2);
    });
  }

  test("an error holds none of the tokens that were read", async () => {
    const wrong: Record<string, (body: Record<string, unknown>) => Response> = {
      "a type that is no text": (body) => Response.json({ ...body, token_type: 7 }),
      "a time that is no number": (body) => Response.json({ ...body, expires_in: "soon" }),
      "a signature that is not Hallkeep's": (body) => Response.json({ ...body, id_token: `${String(body.id_token).slice(0, -8)}AAAAAAAA` }),
      "text that is no JSON": (body) => new Response(`x${JSON.stringify(body)}`, { headers: { "content-type": "application/json" } }),
    };
    for (const [how, alter] of Object.entries(wrong)) {
      const one = await signedIn();
      const tokens: string[] = [];
      let body: Record<string, string> | undefined;
      const fetch = (async (u: string, i: RequestInit) => {
        if (!String(u).endsWith("/oauth/token")) return one.fake.fetch(u, i);
        // Asked again, it is the same answer, as Hallkeep gives within 30 seconds.
        if (!body) {
          body = (await (await one.fake.fetch(u, i)).json()) as Record<string, string>;
          tokens.push(body.access_token!, body.refresh_token!, body.id_token!);
        }
        return alter(body);
      }) as typeof globalThis.fetch;
      const app = createHallkeep({ ...one.options, fetch });
      const error = await app.refresh(one.browser.request("/")).then(
        () => undefined,
        (error: unknown) => error,
      );
      expect([how, error instanceof HallkeepError]).toEqual([how, true]);
      const logged = Bun.inspect(error, { depth: 20 }) + inspect(error, { depth: 20, maxStringLength: Infinity });
      // A parser quotes the beginning of what it could not read, so a part of a token counts.
      const found = tokens.filter((token) => logged.includes(token.slice(0, 16)));
      expect([how, found]).toEqual([how, []]);
    }
  });

  test("on Workers no request waits for what another began", async () => {
    const own = Object.getOwnPropertyDescriptor(navigator, "userAgent");
    Object.defineProperty(navigator, "userAgent", { value: "Cloudflare-Workers", configurable: true });
    try {
      const one = await signedIn();
      let asked = 0;
      // The first request has ended: what it asked never comes.
      const fetch = (async (u: string, i: RequestInit) =>
        String(u).endsWith("/oauth/token") && ++asked === 1 ? new Promise<Response>(() => {}) : one.fake.fetch(u, i)) as typeof globalThis.fetch;
      const app = createHallkeep({ ...one.options, fetch });
      void app.refresh(one.browser.request("/"));
      while (asked === 0) await Bun.sleep(1);
      expect(await app.refresh(one.browser.request("/"))).not.toBeNull();
    } finally {
      if (own) Object.defineProperty(navigator, "userAgent", own);
      else delete (navigator as { userAgent?: string }).userAgent;
    }
  });

  test("when Hallkeep says that it is over, it is over", async () => {
    const one = await signedIn();
    const request = one.browser.request("/");
    one.fake.end();
    expect(await one.app.refresh(request)).toBeNull();
    expect(await one.app.session(request)).toBeNull();
  });

  test("when Hallkeep does not answer, the sign-in is kept and nobody counts as signed in", async () => {
    const one = await signedIn();
    one.fake.down = 503;
    await expect(one.app.refresh(one.browser.request("/"))).rejects.toMatchObject({ code: "unavailable", status: 503 });
    one.fake.down = undefined;
    expect(await one.app.refresh(one.browser.request("/"))).not.toBeNull();
  });

  test("signing out while Hallkeep is asked stays signed out", async () => {
    const one = await signedIn();
    const request = one.browser.request("/");
    const held = gate();
    one.fake.wait = held.wait;
    const under = one.app.refresh(request);
    await Bun.sleep(20);
    await one.signOut();
    held.open();
    expect(await under).toBeNull();
    expect(await one.app.session(request)).toBeNull();
  });
});

describe("signing out from the app", () => {
  test("holds against a refresh that writes afterwards", async () => {
    const { store, held } = slow();
    const one = setUp({ store });
    await one.signIn();
    const request = one.browser.request("/");
    const write = gate();
    const asked = gate();
    held.wait = write.wait;
    held.asked = asked.open;
    const under = one.app.refresh(request);
    await asked.wait;
    await one.signOut();
    write.open();
    await under;
    held.wait = undefined;
    expect(await one.app.session(request)).toBeNull();
  });

  test("ends the sign-in and sends the browser to Hallkeep to end it there", async () => {
    const one = await signedIn();
    const before = one.browser.request("/");
    const response = await one.signOut();
    expect(response.status).toBe(303);
    const to = new URL(response.headers.get("location")!);
    expect(to.origin + to.pathname).toBe(`${ISSUER}/oauth/sign-out`);
    expect(to.searchParams.get("post_logout_redirect_uri")).toBe(`${APP}/`);
    expect(to.searchParams.get("id_token_hint")!.split(".")).toHaveLength(3);
    // Also for a copy of the cookie.
    expect(await one.app.session(before)).toBeNull();
    expect(one.browser.jar.size).toBe(0);
  });

  test("another site cannot do it for them, nor a link", async () => {
    const one = await signedIn();
    for (const headers of [
      { "sec-fetch-site": "cross-site" },
      { "sec-fetch-site": "same-site" },
      { origin: "https://other.example.com" },
      { origin: "null" },
    ]) {
      expect((await one.signOut(headers)).status).toBe(403);
    }
    expect((await one.handle(one.browser.request(one.app.signOutPath))).status).toBe(405);
    expect(await one.session()).not.toBeNull();
    expect((await one.signOut({ origin: APP })).status).toBe(303);
  });
});

/** What Hallkeep sends to say that the sign-in of this browser is over. */
async function telling(one: ReturnType<typeof setUp>, claims: Record<string, unknown> = {}, typ = "logout+jwt", signed = sign) {
  const session = await one.session();
  const sid = JSON.parse(atob(session!.accessToken.split(".")[1]!.replaceAll("-", "+").replaceAll("_", "/"))).sid;
  return signed(typ, { sid, events: { "http://schemas.openid.net/event/backchannel-logout": {} }, ...claims });
}

describe("signing out from Hallkeep", () => {
  test("a body that breaks off is refused, and nothing is thrown", async () => {
    const one = await signedIn();
    const body = new ReadableStream({ pull: (stream) => stream.error(new Error("aborted")) });
    const request = new Request(`${APP}/auth/backchannel`, { method: "POST", body, duplex: "half" } as RequestInit);
    expect((await one.app.handle(request))?.status).toBe(400);
  });

  test("ends the sign-in that it names", async () => {
    const one = await signedIn();
    const response = await one.logout(await telling(one));
    expect(response.status).toBe(200);
    expect(response.headers.get("cache-control")).toBe("no-store");
    expect(await one.session()).toBeNull();
  });

  for (const [what, claims, typ, signed] of [
    ["for another app", { aud: "app-two" }, "logout+jwt", sign],
    ["from another issuer", { iss: "https://other.example.com" }, "logout+jwt", sign],
    ["that has ended", { exp: Math.floor(Date.now() / 1000) - 120 }, "logout+jwt", sign],
    ["that Hallkeep did not sign", {}, "logout+jwt", forged],
    ["that is an ID token", {}, "JWT", sign],
    ["with a nonce", { nonce: "x" }, "logout+jwt", sign],
    ["that tells of no sign-out", { events: {} }, "logout+jwt", sign],
    ["that names no sign-in", { sid: undefined }, "logout+jwt", sign],
  ] as const) {
    test(`a token ${what} ends nothing`, async () => {
      const one = await signedIn();
      expect((await one.logout(await telling(one, claims, typ, signed))).status).toBe(400);
      expect(await one.session()).not.toBeNull();
    });
  }
});

describe("the check of a token in an API", () => {
  const check = () => tokenCheck({ issuer: ISSUER, clientId: CLIENT, fetch: setUp().fake.fetch });
  const send = (token: string) => new Request("https://api.example.com/", { headers: { authorization: `Bearer ${token}` } });

  test("takes an access token of the app", async () => {
    const found = await check()(send(await sign("at+jwt", { scope: "openid email", sid: "s1" })));
    expect(found).toMatchObject({ sub: PERSON.sub, scopes: ["openid", "email"], sid: "s1" });
  });

  for (const [what, token, says] of [
    ["for another app", () => sign("at+jwt", { aud: "app-two" }), "for another app"],
    ["from another issuer", () => sign("at+jwt", { iss: "https://other.example.com" }), "is not from"],
    ["that has ended", () => sign("at+jwt", { exp: Math.floor(Date.now() / 1000) - 60 }), "has ended"],
    ["that is an ID token", () => sign("JWT", {}), "not an access token"],
    ["that Hallkeep did not sign", () => forged("at+jwt", {}), "cannot be checked"],
    ["without an end", () => sign("at+jwt", { exp: undefined }), "exp is not right"],
    ["that is no token", async () => "abc", "cannot be checked"],
    ["without a signature", async () => `${btoa('{"alg":"none","typ":"at+jwt"}')}.${btoa(JSON.stringify({ iss: ISSUER, aud: CLIENT, sub: "x", exp: 9e9 }))}.`, "cannot be checked"],
  ] as const) {
    test(`refuses one ${what}, and says so`, async () => {
      const refused = await check()(send(await token())).catch((error) => error);
      expect(refused).toMatchObject({ name: "HallkeepError", code: "token", status: 401 });
      expect(refused.message).toContain(says);
      expect(refused.response().headers.get("www-authenticate")).toBe('Bearer error="invalid_token"');
    });
  }

  test("asks for the header when there is none", async () => {
    await expect(check()(new Request("https://api.example.com/"))).rejects.toThrow("Authorization: Bearer");
  });

  test("an app has its own check", async () => {
    const one = await signedIn();
    const session = await one.session();
    expect(await createHallkeep(one.options).check(session!.accessToken)).toMatchObject({ sub: PERSON.sub });
  });
});
