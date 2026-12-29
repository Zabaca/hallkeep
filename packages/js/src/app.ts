// Sign-in for an app on a server: the routes under /auth, and who is signed in at which organization.
//
// The browser gets one cookie, which holds a sealed random id and nothing else. The tokens are in the
// app's store, under that id, and sealed too. openid-client speaks the protocol; what is here keeps
// its answers and says when to ask again.

import { base64url, jwtVerify } from "jose";
import * as oidc from "openid-client";
import { type ForBrowser, forBrowser } from "./browser.ts";
import { appAddress, returnPath, settingPath } from "./address.ts";
import { type At, keysAreAway, tokenCheck, type TokenCheck, tokenWho, type TokenWho } from "./check.ts";
import { cookiesOf, setCookie } from "./cookies.ts";
import { HallkeepError, type Log, noting, toConsole } from "./errors.ts";
import { ALGORITHMS, issuerAt } from "./issuer.ts";
import { askedFor, claimedId, mustBeAt, organizationId, type Present, presents, type Told, told } from "./person.ts";
import { sealer } from "./seal.ts";
import type { Store } from "./store.ts";

export interface Options<Role extends string = string> {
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
  /** The app's own roles, by the short names that they have in Hallkeep: `["editor", "reader"]`. Only
   * these are ever asked for or told. */
  roles?: readonly Role[];
  /** Where the routes of the library are. `/auth` without it. */
  path?: string;
  /** Where people are after signing out. `/` without it. */
  afterSignOut?: string;
  /** Where the words of a fault in these settings go, which no visitor sees. The console without it. */
  log?: Log;
  fetch?: typeof globalThis.fetch;
}

/** A sign-in to this app: somebody, at one organization. A browser has one at a time. */
export interface Session<Role extends string = string> extends Present<Role> {
  /** For an API that checks it with `tokenCheck`. Keep it on the server: it is left out when the session
   * is copied or made into JSON. */
  readonly accessToken: string;
  /** When the access token ends. `session` gets a new one before that. */
  expiresAt: Date;
}

/** Where a sign-in leads. */
export interface SignInOptions {
  /** The id of the organization to sign in at. Whoever cannot open the app through it is refused.
   * Without it somebody who has several is asked by Hallkeep. */
  organization?: string;
}

export interface Hallkeep<Role extends string = string> {
  /** Answers the library's own routes, and gives null for every other request. */
  handle(request: Request): Promise<Response | null>;
  /**
   * Who is signed in in this browser, or null. When the access token is about to end, Hallkeep is asked
   * whether they may still be, and what their roles are.
   *
   * **Give the organization that the page or the form is about,** as its address names it. Somebody who
   * went over to another customer in another tab is then turned away with the code `organization`, where
   * they would otherwise read or change the wrong one's.
   */
  session(request: Request, at?: At): Promise<Session<Role> | null>;
  /** The same, asking Hallkeep now: before what cannot be undone, and not for every request. Each call uses
   * up a refresh token, and several at one moment from several copies of the app can sign somebody out. On
   * Workers, each request counts as a copy. */
  refresh(request: Request, at?: At): Promise<Session<Role> | null>;
  /** What a page may be told of a session, as plain data: for the provider of `@hallkeep/js/react`, or for a
   * script of your own. The route `/auth/me` answers the same. */
  forBrowser(session: Session<Role> | null): ForBrowser<Role>;
  /** Where a link to sign in leads. `returnTo` is a path of this app. */
  signInPath(returnTo?: string, options?: SignInOptions): string;
  /** Where a link to sign up leads, for an app that takes people who are new. */
  signUpPath(returnTo?: string, options?: SignInOptions): string;
  /** Where a form sends its POST to go over to another organization: with the field `organization`, its
   * id, or without it to be asked by Hallkeep, and with `return_to`, a path of this app. */
  readonly switchPath: string;
  /** Where a form sends its POST to sign out. */
  readonly signOutPath: string;
  /** A page that says what went wrong with `request`. For somebody at another organization it has the
   * button to go over. */
  problem(error: HallkeepError, request: Request): Response;
  /** Checks an access token of this app, in an API. */
  readonly check: TokenCheck;
  /** Checks one and asks Hallkeep who that is by now, with their roles. */
  readonly who: TokenWho<Role>;
}

/** How long a sign-in is kept at most. Hallkeep ends it sooner when the organization says so. */
const KEPT = 30 * 24 * 60 * 60;
/** How long somebody has from the link to sign in until they are back. */
const BEGUN = 10 * 60;
/** How many sign-ins of one browser wait at once, as in Hallkeep. */
const WAITING = 10;
/** An access token that ends within this is replaced now. */
const SOON = 30_000;
const SCOPES = "openid profile email roles offline_access";
const LOGOUT_EVENT = "http://schemas.openid.net/event/backchannel-logout";

/** What a sign-in began with, sealed in a cookie of its own, so that two tabs do not share one. */
interface Begun {
  state: string;
  nonce: string;
  verifier: string;
  returnTo: string;
  /** The organization that it was begun for, if one was named. */
  organization?: string;
}

interface Kept extends Told {
  /** The key it is under, so that one that was moved in the store counts for nobody. */
  key: string;
  /** Hallkeep's id of this sign-in. */
  sid: string;
  refreshToken: string;
  accessToken: string;
  accessEnds: number;
  idToken: string;
  /** False from the new token on until Hallkeep has said who they are by now: what stands here is older. */
  whole: boolean;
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

export function createHallkeep<const Role extends string = never>(options: Options<Role>): Hallkeep<Role> {
  const { issuer, clientId, clientSecret, store, log = toConsole } = options;
  for (const [name, value] of Object.entries({ clientId, clientSecret, store })) {
    if (!value) throw new HallkeepError("settings", `The ${name} is missing. See the README of @hallkeep/js.`);
  }
  if ([store.get, store.set, store.delete].some((one) => typeof one !== "function")) {
    throw new HallkeepError("settings", "The store has to have get, set and delete. See the README of @hallkeep/js.");
  }
  const app = appAddress(options.url);
  const base = settingPath("path", options.path ?? "/auth").replace(/\/$/, "");
  const after = settingPath("afterSignOut", options.afterSignOut ?? "/");
  const present = presents<Role>(options.roles ?? []);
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
    // One of a version that kept less counts for nobody: they sign in again.
    if (!kept || kept.key !== key || typeof kept.whole !== "boolean") return undefined;
    if (await store.get(under("ended", kept.sid))) {
      await store.delete(key);
      return undefined;
    }
    return kept;
  }

  async function keep(kept: Kept): Promise<void> {
    await store.set(kept.key, await seals.seal("hallkeep-record", kept, KEPT), KEPT);
  }

  function shown(kept: Kept): Session<Role> {
    const session = { ...present(kept), expiresAt: new Date(kept.accessEnds) };
    // Not among what is copied, so that a page that is given the session does not carry the token along.
    return Object.defineProperty(session, "accessToken", { value: kept.accessToken, enumerable: false }) as Session<Role>;
  }

  const late = () =>
    new HallkeepError("settings", "The store does not give what was written to it last, so people are signed out. It has to do so from every copy of the app: a database or Redis does, Workers KV does not.");

  /** Ends a sign-in to this app at Hallkeep, and leaves them signed in there. That it is over here does not
   * wait for it. */
  async function giveBack(configuration: oidc.Configuration, refreshToken: string): Promise<void> {
    await oidc.tokenRevocation(configuration, refreshToken).catch(() => undefined);
  }

  /** Once more when the answer was lost: within 30 seconds Hallkeep gives the same one again. */
  async function twice<T>(ask: () => Promise<T>): Promise<T> {
    try {
      return await ask();
    } catch (error) {
      if (lost(error)) return ask();
      throw error;
    }
  }

  /** Asks Hallkeep who they are by now, with a new token unless `renews` is false and the one there holds. */
  async function ask(key: string, renews: boolean): Promise<Session<Role> | null> {
    const { configuration } = await read();
    // What is in the store now, and not what a request read before: each refresh token is used once.
    let kept = await load(key);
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

    /** What they had here is somebody else's or another organization's, so nothing of it goes on. */
    const another = async (refreshToken: string): Promise<never> => {
      await store.delete(key);
      await giveBack(configuration, refreshToken);
      throw new HallkeepError("sign_in", "Hallkeep answered for somebody else, or for another organization, than this sign-in is for. Sign in again.");
    };
    let next = kept;
    if (renews || kept.accessEnds - Date.now() <= SOON) {
      let tokens: Awaited<ReturnType<typeof oidc.refreshTokenGrant>>;
      try {
        let first = true;
        tokens = await twice(async () => {
          // Asked again seconds later: another process may have gone on from it, and it is used up.
          if (!first) kept = (await load(key)) ?? kept!;
          first = false;
          return oidc.refreshTokenGrant(configuration, kept!.refreshToken);
        });
      } catch (error) {
        return over(error);
      }
      const refreshToken = tokens.refresh_token ?? kept.refreshToken;
      const claims = tokens.claims();
      if (claims && (claims.sub !== kept.person.sub || claimedId(claims) !== kept.organization.id)) return another(refreshToken);
      const now = await load(key);
      // Signed out while Hallkeep was asked: it stays so.
      if (!now) return null;
      if (now.refreshToken === kept.refreshToken) {
        next = {
          ...kept,
          refreshToken,
          accessToken: tokens.access_token,
          accessEnds: Date.now() + (tokens.expiresIn() ?? 0) * 1000,
          idToken: tokens.id_token ?? kept.idToken,
          whole: false,
        };
        // Kept before anything else is asked: the token that was used up is good for nothing now.
        await keep(next);
      } else {
        // Another process wrote the same answer, or went on from it. What it wrote stays.
        next = now;
      }
    }
    const { refreshToken } = next;
    let says: Record<string, unknown>;
    try {
      says = await oidc.fetchUserInfo(configuration, next.accessToken, kept.person.sub);
    } catch (error) {
      return over(error);
    }
    const found = told(kept.person.sub, kept.organization.id, says);
    if (!found) return another(refreshToken);
    const now = await load(key);
    if (!now) return null;
    if (now.refreshToken !== refreshToken) {
      // The one from before again: whoever reads next would send a token that was used up.
      if (now.refreshToken === kept.refreshToken) throw late();
      // Another process went on from there. Its token stays, and it may not have heard yet who they are.
      return shown({ ...now, ...found });
    }
    next = { ...now, ...found, whole: true };
    await keep(next);
    return shown(next);
  }

  // Requests of one page come at once. In one process they share one refresh. Not on Workers, where
  // what one request began never comes to another once the first has ended: there each asks, and gets
  // Hallkeep's same answer.
  const shares = globalThis.navigator?.userAgent !== "Cloudflare-Workers";
  const asking = new Map<string, Promise<Session<Role> | null>>();
  function refreshed(key: string, renews: boolean): Promise<Session<Role> | null> {
    if (!shares) return ask(key, renews);
    let running = asking.get(key);
    if (!running) {
      running = ask(key, renews).finally(() => asking.delete(key));
      asking.set(key, running);
    }
    return running;
  }

  /** Sends the browser to Hallkeep, to come back signed in at the organization that is named. */
  async function begin(request: Request, wanted: { returnTo: string | null; organization: string | null; isNew?: boolean }): Promise<Response> {
    const organization = wanted.organization === null ? undefined : organizationId(wanted.organization);
    if (wanted.organization !== null && !organization) {
      throw new HallkeepError("sign_in", "This link names an organization by something that is no id. Sign in without it.");
    }
    const { configuration } = await read();
    const begun: Begun = {
      state: oidc.randomState(),
      nonce: oidc.randomNonce(),
      verifier: oidc.randomPKCECodeVerifier(),
      returnTo: returnPath(wanted.returnTo),
      ...(organization ? { organization } : {}),
    };
    const to = oidc.buildAuthorizationUrl(configuration, {
      redirect_uri: redirectUri,
      scope: SCOPES,
      state: begun.state,
      nonce: begun.nonce,
      code_challenge: await oidc.calculatePKCECodeChallenge(begun.verifier),
      code_challenge_method: "S256",
      ...(organization ? { organization } : {}),
      ...(wanted.isNew ? { prompt: "create" } : {}),
    });
    // The oldest of too many go, or the browser's cookies would outgrow what a server reads.
    const waiting = [...cookiesOf(request).keys()].filter((one) => one.startsWith(begunName)).sort();
    const dropped = waiting.slice(0, Math.max(0, waiting.length - WAITING + 1)).map((one) => setCookie(one, "", 0));
    // Every time in base 36 has eight letters until the year 2059, so names sort by age.
    const cookie = `${begunName}${Date.now().toString(36)}-${begun.state.slice(0, 16)}`;
    const sealed = await seals.seal("hallkeep-begin", begun, BEGUN);
    return redirect(to.href, [...dropped, setCookie(cookie, sealed, BEGUN)]);
  }

  /** A link to sign in or up. Anybody can write one, so it takes nobody from one organization to another. */
  async function signIn(request: Request, url: URL, isNew: boolean): Promise<Response> {
    const organization = url.searchParams.get("organization");
    if (organization !== null) {
      const key = await keyOf(request);
      const kept = key ? await load(key) : undefined;
      if (kept) mustBeAt(organization, kept.organization);
    }
    return begin(request, { returnTo: url.searchParams.get("return_to"), organization, isNew });
  }

  /** The cookie does not come with another site's form. This turns away a sister host's too. */
  function isFromHere(request: Request): boolean {
    const site = request.headers.get("sec-fetch-site");
    const origin = request.headers.get("origin");
    return site ? site === "same-origin" || site === "none" : origin === null || origin === app.origin;
  }

  async function change(request: Request): Promise<Response> {
    if (!isFromHere(request)) return new Response("Change the organization from a page of this app.", { status: 403 });
    const long = (request.headers.get("content-length") ?? "0").length > 5;
    const sent = new URLSearchParams(long ? "" : await request.text().catch(() => ""));
    // Where they are now stays until they are back, so nothing is lost when they turn around.
    return begin(request, { returnTo: sent.get("return_to"), organization: sent.get("organization") });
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
    let says: Record<string, unknown>;
    try {
      tokens = await oidc.authorizationCodeGrant(configuration, answered, {
        expectedState: begun.state,
        expectedNonce: begun.nonce,
        pkceCodeVerifier: begun.verifier,
        idTokenExpected: true,
      });
      says = await oidc.fetchUserInfo(configuration, tokens.access_token, tokens.claims()!.sub);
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

    const at = claimedId(claims);
    if (!at) {
      throw new HallkeepError("settings", "The ID token names no organization. Check that the issuer is a Hallkeep, and not one older than this library.");
    }
    const found = told(claims.sub, at, says);
    if (!found || (begun.organization && begun.organization !== at)) {
      await giveBack(configuration, tokens.refresh_token);
      throw new HallkeepError("sign_in", "Hallkeep signed you in at another organization than was asked for, so it was not taken. Sign in again.");
    }

    const id = random();
    const key = under("signed-in", await digest(id));
    await keep({
      ...found,
      key,
      sid: claims.sid,
      refreshToken: tokens.refresh_token,
      accessToken: tokens.access_token,
      accessEnds: Date.now() + (tokens.expiresIn() ?? 0) * 1000,
      idToken: tokens.id_token!,
      whole: true,
    });
    if ((await load(key))?.refreshToken !== tokens.refresh_token) throw late();
    // Who was signed in here before, if anyone, is replaced, and that sign-in ends at Hallkeep too.
    const before = await keyOf(request);
    const replaced = before ? await load(before) : undefined;
    if (before) await store.delete(before);
    if (replaced) await giveBack(configuration, replaced.refreshToken);
    return redirect(`${app.origin}${begun.returnTo}`, [
      setCookie(cookie, "", 0),
      setCookie(name, await seals.seal("hallkeep-session", id, KEPT), KEPT),
    ]);
  }

  async function signOut(request: Request): Promise<Response> {
    if (!isFromHere(request)) return new Response("Sign out from a page of this app.", { status: 403 });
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
    } catch (error) {
      if (keysAreAway(error)) {
        // Nothing is known of the token, so Hallkeep has to send it again.
        const why = "Hallkeep's keys could not be read. Send it again.";
        return Response.json({ error: "temporarily_unavailable", error_description: why }, { status: 503, headers: { "cache-control": "no-store" } });
      }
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

  const tells = (session: Session<Role> | null) => forBrowser(base, options.roles ?? [], session);

  /** Who is there, for a page that somebody comes back to. Scripts of other sites cannot read it. */
  async function me(request: Request): Promise<Response> {
    try {
      return Response.json(tells(await noting(log, () => here(request))), { headers: { "cache-control": "no-store", "x-content-type-options": "nosniff" } });
    } catch (error) {
      if (error instanceof HallkeepError) return error.response();
      throw error;
    }
  }

  /** The page that `request` was for, to go back to: of a link to sign in the one that it leads to, and of
   * a form none, since what it sent is not sent again. */
  function wanted(request: Request): string {
    const { pathname, search, searchParams } = new URL(request.url);
    if (pathname.startsWith(`${base}/`)) return returnPath(searchParams.get("return_to"));
    return request.method === "GET" ? returnPath(`${pathname}${search}`) : "/";
  }

  function problem(error: HallkeepError, request: Request): Response {
    const { organization } = error;
    const to = wanted(request);
    const field = (name: string, value: string) => `<input type="hidden" name="${name}" value="${escaped(value)}">`;
    const onward =
      error.code === "organization" && organization
        ? `<form method="post" action="${base}/switch">${field("organization", organization)}${field("return_to", to)}<p>The button signs you in there and opens ${to === "/" ? "the front page" : `<b>${escaped(to)}</b>`}.${request.method === "GET" ? "" : " What you sent is not sent again."}</p><button>Go to the other organization</button></form><p><a href="/">Stay here</a></p>`
        : `<p><a href="${escaped(signInPath(to))}">Sign in</a></p>`;
    const heading = error.code === "organization" ? "You are at another organization" : "That did not work";
    const html = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${heading}</title><main><h1>${heading}</h1><p>${escaped(error.shown)}</p>${onward}</main></html>`;
    return new Response(html, {
      status: error.status,
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
        // The button on it is pressed by whoever sees it, so no other page shows it in a frame.
        "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
        "referrer-policy": "no-referrer",
      },
    });
  }

  function leads(route: string, returnTo?: string, { organization }: SignInOptions = {}): string {
    const query = new URLSearchParams();
    if (returnTo) query.set("return_to", returnTo);
    if (organization !== undefined) query.set("organization", organization);
    return `${base}/${route}${query.size > 0 ? `?${query}` : ""}`;
  }
  const signInPath = (returnTo?: string, options?: SignInOptions) => leads("sign-in", returnTo, options);

  async function handle(request: Request): Promise<Response | null> {
    const url = new URL(request.url);
    const route = url.pathname.startsWith(`${base}/`) ? url.pathname.slice(base.length + 1) : "";
    const get = request.method === "GET";
    const post = request.method === "POST";
    try {
      return await noting(log, () => answer());
    } catch (error) {
      if (error instanceof HallkeepError) return problem(error, request);
      throw error;
    }

    async function answer(): Promise<Response | null> {
      if (route === "sign-in" || route === "sign-up") return get ? await signIn(request, url, route === "sign-up") : method("GET");
      if (route === "me") return get ? await me(request) : method("GET");
      if (route === "switch") return post ? await change(request) : method("POST");
      if (route === "callback") return get ? await callback(request, url) : method("GET");
      if (route === "sign-out") return post ? await signOut(request) : method("POST");
      if (route === "backchannel") return post ? await backchannel(request) : method("POST");
      return null;
    }
  }

  /** The sign-in of this browser, held against the organization that is asked for before Hallkeep is. */
  async function here(request: Request, at?: At, now = false): Promise<Session<Role> | null> {
    const asked = askedFor(at);
    const key = await keyOf(request);
    const kept = key ? await load(key) : undefined;
    if (!key || !kept) return null;
    mustBeAt(asked, kept.organization);
    return !now && kept.whole && kept.accessEnds - Date.now() > SOON ? shown(kept) : refreshed(key, now);
  }

  const tokens = { issuer, clientId, log, ...(options.fetch ? { fetch: options.fetch } : {}) };
  return {
    handle,
    session: (request, at) => noting(log, () => here(request, at)),
    refresh: (request, at) => noting(log, () => here(request, at, true)),
    forBrowser: tells,
    signInPath,
    signUpPath: (returnTo, options) => leads("sign-up", returnTo, options),
    switchPath: `${base}/switch`,
    signOutPath: `${base}/sign-out`,
    problem,
    check: tokenCheck(tokens),
    who: tokenWho<Role>({ ...tokens, roles: options.roles ?? [] }),
  };
}
