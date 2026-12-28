// Sign-in for an app on a server: the routes under /auth, and who is signed in.
//
// The browser gets one cookie, which holds a sealed random id and nothing else. The tokens are in the
// app's store, under that id, and sealed too. openid-client speaks the protocol; what is here keeps
// its answers and says when to ask again.

import { base64url, jwtVerify } from "jose";
import * as oidc from "openid-client";
import { appAddress, returnPath } from "./address.ts";
import { tokenCheck, type TokenCheck } from "./check.ts";
import { cookiesOf, setCookie } from "./cookies.ts";
import { HallkeepError } from "./errors.ts";
import { ALGORITHMS, issuerAt } from "./issuer.ts";
import { sealer } from "./seal.ts";
import type { Store } from "./store.ts";

export interface Options {
  /** Hallkeep's public address, exactly as it is set there. */
  issuer: string;
  clientId: string;
  clientSecret: string;
  /** The app's own address, without a path: https://app.example.com. */
  url: string;
  /** 32 random bytes or more in base64, which seal the cookie and the store:
   * `openssl rand -base64 32`. */
  secret: string;
  store: Store;
  /** Where the routes of the library are. `/auth` without it. */
  path?: string;
  /** Where people are after signing out. `/` without it. */
  afterSignOut?: string;
  fetch?: typeof globalThis.fetch;
}

/** An organization of Hallkeep. Nothing gives it yet. */
export interface Organization {
  id: string;
  /** Its short name, which can change. Go by the id. */
  name: string;
}

/** Who is signed in. */
export interface Person {
  /** The id that does not change. Keep this, and nothing else, as who they are. */
  sub: string;
  name?: string;
  /** Left out unless Hallkeep knows that the address is theirs. */
  email?: string;
  emailVerified?: boolean;
  organization?: Organization;
}

/** A sign-in to this app. */
export interface Session {
  person: Person;
  /** For an API that checks it with `tokenCheck`. Keep it on the server. */
  accessToken: string;
  /** When the access token ends. `session` gets a new one before that. */
  expiresAt: Date;
}

export interface Hallkeep {
  /** Answers the library's own routes, and gives null for every other request. */
  handle(request: Request): Promise<Response | null>;
  /** Who is signed in in this browser, or null. When the access token is about to end, Hallkeep is
   * asked whether they may still be. */
  session(request: Request): Promise<Session | null>;
  /** The same, asking Hallkeep now. */
  refresh(request: Request): Promise<Session | null>;
  /** Where a link to sign in leads. `returnTo` is a path of this app. */
  signInPath(returnTo?: string): string;
  /** Where a form sends its POST to sign out. */
  readonly signOutPath: string;
  /** Checks an access token of this app, in an API. */
  readonly check: TokenCheck;
}

/** How long a sign-in is kept at most. Hallkeep ends it sooner when the organization says so. */
const KEPT = 30 * 24 * 60 * 60;
/** How long somebody has from the link to sign in until they are back. */
const BEGUN = 10 * 60;
/** How many sign-ins of one browser wait at once, as in Hallkeep. */
const WAITING = 10;
/** An access token that ends within this is replaced now. */
const SOON = 30_000;
const SCOPES = "openid profile email offline_access";
const LOGOUT_EVENT = "http://schemas.openid.net/event/backchannel-logout";

/** What a sign-in began with, sealed in a cookie of its own, so that two tabs do not share one. */
interface Begun {
  state: string;
  nonce: string;
  verifier: string;
  returnTo: string;
}

interface Kept {
  /** The key it is under, so that one that was moved in the store counts for nobody. */
  key: string;
  person: Person;
  /** Hallkeep's id of this sign-in. */
  sid: string;
  refreshToken: string;
  accessToken: string;
  accessEnds: number;
  idToken: string;
}

function random(): string {
  return base64url.encode(crypto.getRandomValues(new Uint8Array(32)));
}

async function digest(text: string): Promise<string> {
  return base64url.encode(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
}

function escaped(text: string): string {
  return text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function redirect(to: string, cookies: string[] = []): Response {
  const headers = new Headers({ location: to, "cache-control": "no-store", "referrer-policy": "no-referrer" });
  for (const cookie of cookies) headers.append("set-cookie", cookie);
  return new Response(null, { status: 303, headers });
}

/** A route that was asked for in another way than it takes. */
function method(allowed: string): Response {
  return new Response(null, { status: 405, headers: { allow: allowed } });
}

function person(sub: string, told: Record<string, unknown>): Person {
  return {
    sub,
    ...(typeof told.name === "string" ? { name: told.name } : {}),
    ...(typeof told.email === "string" ? { email: told.email, emailVerified: told.email_verified === true } : {}),
  };
}

/** What of a failure may be logged. openid-client keeps on its errors what it read, an answer with
 * tokens in it too, and a parser quotes what it could not read: so only the libraries' own words go on. */
function kind(error: unknown): Error {
  if (!(error instanceof Error)) return new Error("Something that is no Error was thrown.");
  const { code, status, cause } = error as { code?: unknown; status?: unknown; cause?: unknown };
  const why = cause instanceof Error && cause.name === "OperationProcessingError" ? `: ${cause.message}` : "";
  const more = [code, status].filter((one) => typeof one === "string" || typeof one === "number");
  return new Error([`${error.name}: ${error.message}${why}`, ...more].join(", "));
}

/** No answer, or none that can be read: whether the request reached Hallkeep is not known. */
function lost(error: unknown): boolean {
  if (error instanceof TypeError) return true;
  if (!(error instanceof oidc.ClientError)) return false;
  // Without a code, it is something that openid-client has no name for, such as a connection that broke.
  if (error.code === undefined || error.code === "OAUTH_TIMEOUT" || error.code === "OAUTH_PARSE_ERROR") return true;
  return error.cause instanceof Response && error.cause.status >= 500;
}

/** What a failed request to Hallkeep means, for whoever runs the app. */
function failed(error: unknown): HallkeepError {
  if (error instanceof HallkeepError) return error;
  const cause = { cause: kind(error) };
  if (
    (error instanceof oidc.ResponseBodyError && error.error === "invalid_client") ||
    (error instanceof oidc.WWWAuthenticateChallengeError && error.status === 401)
  ) {
    return new HallkeepError("settings", "Hallkeep does not take this clientId and clientSecret. Check them, or make a new secret with: hallkeep app new-secret <app>", cause);
  }
  if (error instanceof oidc.ResponseBodyError && error.status < 500) {
    return new HallkeepError("sign_in", `Hallkeep refused: ${error.error_description ?? error.error}`, cause);
  }
  // An answer that was read and is wrong: its signature, its key or a claim.
  const WRONG = /^OAUTH_(JWT_|JSON_ATTRIBUTE_|INVALID_RESPONSE$|KEY_SELECTION_FAILED$)/;
  if (error instanceof oidc.ClientError && WRONG.test(error.code ?? "")) {
    return new HallkeepError("sign_in", "Hallkeep's answer does not fit this sign-in, so it was not taken. Sign in again.", cause);
  }
  return new HallkeepError("unavailable", "Hallkeep did not answer as it should. Try again in a moment.", cause);
}

export function createHallkeep(options: Options): Hallkeep {
  const { issuer, clientId, clientSecret, store } = options;
  for (const [name, value] of Object.entries({ clientId, clientSecret, store })) {
    if (!value) throw new HallkeepError("settings", `The ${name} is missing. See the README of @hallkeep/js.`);
  }
  const app = appAddress(options.url);
  const base = returnPath(options.path ?? "/auth").replace(/\/$/, "");
  const after = returnPath(options.afterSignOut ?? "/");
  const redirectUri = `${app.origin}${base}/callback`;
  const seals = sealer(options.secret);
  const read = issuerAt(issuer, clientId, clientSecret, options.fetch);

  // `__Host-` has the browser refuse one that another host of the domain set.
  const prefix = app.protocol === "https:" ? "__Host-" : "";
  // Cookies know no ports, so two apps on one machine would share a name without this.
  const name = `${prefix}hallkeep-${clientId.replace(/[^A-Za-z0-9]/g, "").slice(0, 12)}`;
  const begunName = `${name}-begin-`;

  const under = (kind: string, id: string) => `hallkeep:${clientId}:${kind}:${id}`;

  /** The key in the store that this browser's cookie names. */
  async function keyOf(request: Request): Promise<string | undefined> {
    const cookie = cookiesOf(request).get(name);
    if (!cookie) return undefined;
    const id = await seals.open<string>("hallkeep-session", cookie);
    return id ? under("signed-in", await digest(id)) : undefined;
  }

  /** The sign-in under `key`, if Hallkeep has not said that it is over. */
  async function load(key: string): Promise<Kept | undefined> {
    const sealed = await store.get(key);
    if (!sealed) return undefined;
    const kept = await seals.open<Kept>("hallkeep-record", sealed);
    if (!kept || kept.key !== key) return undefined;
    if (await store.get(under("ended", kept.sid))) {
      await store.delete(key);
      return undefined;
    }
    return kept;
  }

  async function keep(kept: Kept): Promise<void> {
    await store.set(kept.key, await seals.seal("hallkeep-record", kept, KEPT), KEPT);
  }

  const shown = (kept: Kept): Session => ({ person: kept.person, accessToken: kept.accessToken, expiresAt: new Date(kept.accessEnds) });

  /** Once more when the answer was lost: within 30 seconds Hallkeep gives the same one again. */
  async function twice<T>(ask: () => Promise<T>): Promise<T> {
    try {
      return await ask();
    } catch (error) {
      if (lost(error)) return ask();
      throw error;
    }
  }

  async function ask(key: string): Promise<Session | null> {
    const { configuration } = await read();
    // What is in the store now, and not what a request read before: each refresh token is used once.
    const kept = await load(key);
    if (!kept) return null;

    const over = async (error: unknown): Promise<null> => {
      if (
        (error instanceof oidc.ResponseBodyError && (error.error === "invalid_grant" || error.error === "unauthorized_client")) ||
        (error instanceof oidc.WWWAuthenticateChallengeError && error.cause.some((one) => one.parameters.error === "invalid_token"))
      ) {
        await store.delete(key);
        return null;
      }
      throw failed(error);
    };

    let tokens: Awaited<ReturnType<typeof oidc.refreshTokenGrant>>;
    try {
      tokens = await twice(() => oidc.refreshTokenGrant(configuration, kept.refreshToken));
    } catch (error) {
      return over(error);
    }
    const claims = tokens.claims();
    if (claims && claims.sub !== kept.person.sub) {
      await store.delete(key);
      throw new HallkeepError("sign_in", "Hallkeep answered for somebody else than who signed in. Sign in again.");
    }
    // Signed out while Hallkeep was asked: it stays so.
    if (!(await load(key))) return null;
    const next: Kept = {
      ...kept,
      refreshToken: tokens.refresh_token ?? kept.refreshToken,
      accessToken: tokens.access_token,
      accessEnds: Date.now() + (tokens.expiresIn() ?? 0) * 1000,
      idToken: tokens.id_token ?? kept.idToken,
    };
    // Kept before anything else is asked: the token that was used up is good for nothing now.
    await keep(next);
    try {
      const told = await oidc.fetchUserInfo(configuration, next.accessToken, kept.person.sub);
      next.person = person(kept.person.sub, told);
    } catch (error) {
      return over(error);
    }
    if (!(await load(key))) return null;
    await keep(next);
    return shown(next);
  }

  // Requests of one page come at once. In one process they share one refresh. Not on Workers, where
  // what one request began never comes to another once the first has ended: there each asks, and gets
  // Hallkeep's same answer.
  const shares = globalThis.navigator?.userAgent !== "Cloudflare-Workers";
  const asking = new Map<string, Promise<Session | null>>();
  function refreshed(key: string): Promise<Session | null> {
    if (!shares) return ask(key);
    let running = asking.get(key);
    if (!running) {
      running = ask(key).finally(() => asking.delete(key));
      asking.set(key, running);
    }
    return running;
  }

  async function signIn(request: Request, url: URL): Promise<Response> {
    const { configuration } = await read();
    const begun: Begun = {
      state: oidc.randomState(),
      nonce: oidc.randomNonce(),
      verifier: oidc.randomPKCECodeVerifier(),
      returnTo: returnPath(url.searchParams.get("return_to")),
    };
    const to = oidc.buildAuthorizationUrl(configuration, {
      redirect_uri: redirectUri,
      scope: SCOPES,
      state: begun.state,
      nonce: begun.nonce,
      code_challenge: await oidc.calculatePKCECodeChallenge(begun.verifier),
      code_challenge_method: "S256",
    });
    // The oldest of too many go, or the browser's cookies would outgrow what a server reads.
    const waiting = [...cookiesOf(request).keys()].filter((one) => one.startsWith(begunName)).sort();
    const dropped = waiting.slice(0, Math.max(0, waiting.length - WAITING + 1)).map((one) => setCookie(one, "", 0));
    // Every time in base 36 has eight letters until the year 2059, so names sort by age.
    const cookie = `${begunName}${Date.now().toString(36)}-${begun.state.slice(0, 16)}`;
    const sealed = await seals.seal("hallkeep-begin", begun, BEGUN);
    return redirect(to.href, [...dropped, setCookie(cookie, sealed, BEGUN)]);
  }

  async function callback(request: Request, url: URL): Promise<Response> {
    const state = url.searchParams.get("state") ?? "";
    const cookies = cookiesOf(request);
    const [cookie, sealed] = [...cookies].find(([one]) => one.startsWith(begunName) && one.endsWith(`-${state.slice(0, 16)}`)) ?? [];
    const begun = sealed ? await seals.open<Begun>("hallkeep-begin", sealed) : undefined;
    if (!state || !cookie || !begun || begun.state !== state) {
      // The same address again, after it was done: they are signed in, so go to the app.
      const key = await keyOf(request);
      if (key && (await load(key))) return redirect(`${app.origin}/`);
      throw new HallkeepError("sign_in", "This browser did not begin this sign-in, or did so more than ten minutes ago. Sign in again.");
    }

    const { configuration } = await read();
    const answered = new URL(redirectUri);
    answered.search = url.search;
    let tokens: Awaited<ReturnType<typeof oidc.authorizationCodeGrant>>;
    let told: Record<string, unknown>;
    try {
      tokens = await oidc.authorizationCodeGrant(configuration, answered, {
        expectedState: begun.state,
        expectedNonce: begun.nonce,
        pkceCodeVerifier: begun.verifier,
        idTokenExpected: true,
      });
      told = await oidc.fetchUserInfo(configuration, tokens.access_token, tokens.claims()!.sub);
    } catch (error) {
      if (error instanceof oidc.AuthorizationResponseError) {
        throw new HallkeepError("sign_in", `Hallkeep did not sign you in: ${error.error_description ?? error.error}`, { cause: kind(error) });
      }
      throw failed(error);
    }
    const claims = tokens.claims()!;
    if (typeof claims.sid !== "string") {
      throw new HallkeepError("settings", "The ID token names no sign-in (sid). Check that the issuer is a Hallkeep.");
    }
    if (!tokens.refresh_token) {
      throw new HallkeepError("settings", "Hallkeep gave no refresh token, so the app could not see when access ends. Turn on offline access for it: hallkeep app change <app> --offline-access true");
    }

    const id = random();
    const key = under("signed-in", await digest(id));
    // Who was signed in here before, if anyone, is replaced.
    const before = await keyOf(request);
    if (before) await store.delete(before);
    await keep({
      key,
      person: person(claims.sub, told),
      sid: claims.sid,
      refreshToken: tokens.refresh_token,
      accessToken: tokens.access_token,
      accessEnds: Date.now() + (tokens.expiresIn() ?? 0) * 1000,
      idToken: tokens.id_token!,
    });
    return redirect(`${app.origin}${begun.returnTo}`, [
      setCookie(cookie, "", 0),
      setCookie(name, await seals.seal("hallkeep-session", id, KEPT), KEPT),
    ]);
  }

  async function signOut(request: Request): Promise<Response> {
    // The cookie does not come with another site's form. This turns away a sister host's too.
    const site = request.headers.get("sec-fetch-site");
    const origin = request.headers.get("origin");
    if (site ? site !== "same-origin" && site !== "none" : origin !== null && origin !== app.origin) {
      return new Response("Sign out from a page of this app.", { status: 403 });
    }
    const gone = [setCookie(name, "", 0)];
    const key = await keyOf(request);
    const kept = key ? await load(key) : undefined;
    if (!key || !kept) return redirect(`${app.origin}${after}`, gone);
    // Also for a refresh that is under way.
    await store.set(under("ended", kept.sid), "1", KEPT);
    await store.delete(key);
    const { configuration } = await read();
    const end = oidc.buildEndSessionUrl(configuration, {
      id_token_hint: kept.idToken,
      post_logout_redirect_uri: `${app.origin}${after}`,
    });
    return redirect(end.href, gone);
  }

  /** OpenID Connect Back-Channel Logout: Hallkeep says that a sign-in is over. */
  async function backchannel(request: Request): Promise<Response> {
    const refuse = (why: string) =>
      Response.json({ error: "invalid_request", error_description: why }, { status: 400, headers: { "cache-control": "no-store" } });
    // A body that breaks off holds no token.
    const long = (request.headers.get("content-length") ?? "0").length > 5;
    const sent = long ? "" : await request.text().catch(() => "");
    const token = new URLSearchParams(sent).get("logout_token");
    if (!token) return refuse("Send the form field logout_token.");
    const { keys } = await read();
    let claims: Record<string, unknown>;
    try {
      ({ payload: claims } = await jwtVerify(token, keys, {
        issuer,
        audience: clientId,
        typ: "logout+jwt",
        algorithms: ALGORITHMS,
        requiredClaims: ["exp", "iat", "jti"],
        clockTolerance: 5,
      }));
    } catch {
      return refuse("The logout token is not one of this Hallkeep for this app, or it has ended.");
    }
    const events = claims.events as Record<string, unknown> | undefined;
    if (typeof events?.[LOGOUT_EVENT] !== "object" || "nonce" in claims || typeof claims.sid !== "string") {
      return refuse("This is not a logout token that names a sign-in.");
    }
    // When the store fails, this throws, and Hallkeep tries again.
    await store.set(under("ended", claims.sid), "1", KEPT);
    return new Response(null, { status: 200, headers: { "cache-control": "no-store" } });
  }

  function problem(error: HallkeepError): Response {
    const html = `<!doctype html><meta charset="utf-8"><title>Sign-in</title><p>${escaped(error.message)}</p><p><a href="${base}/sign-in">Sign in</a></p>`;
    return new Response(html, {
      status: error.status,
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
        "content-security-policy": "default-src 'none'",
        "referrer-policy": "no-referrer",
      },
    });
  }

  async function handle(request: Request): Promise<Response | null> {
    const url = new URL(request.url);
    const route = url.pathname.startsWith(`${base}/`) ? url.pathname.slice(base.length + 1) : "";
    const get = request.method === "GET";
    const post = request.method === "POST";
    try {
      if (route === "sign-in") return get ? await signIn(request, url) : method("GET");
      if (route === "callback") return get ? await callback(request, url) : method("GET");
      if (route === "sign-out") return post ? await signOut(request) : method("POST");
      if (route === "backchannel") return post ? await backchannel(request) : method("POST");
      return null;
    } catch (error) {
      if (error instanceof HallkeepError) return problem(error);
      throw error;
    }
  }

  return {
    handle,
    async session(request) {
      const key = await keyOf(request);
      const kept = key ? await load(key) : undefined;
      if (!key || !kept) return null;
      return kept.accessEnds - Date.now() > SOON ? shown(kept) : refreshed(key);
    },
    async refresh(request) {
      const key = await keyOf(request);
      return key ? refreshed(key) : null;
    },
    signInPath(returnTo) {
      return returnTo ? `${base}/sign-in?return_to=${encodeURIComponent(returnTo)}` : `${base}/sign-in`;
    },
    signOutPath: `${base}/sign-out`,
    check: tokenCheck({ issuer, clientId, ...(options.fetch ? { fetch: options.fetch } : {}) }),
  };
}
