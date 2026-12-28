// A stand-in for Hallkeep in the memory of the test, for what a real one does not do: send what is
// wrong. It is stricter than Hallkeep with a refresh token: one that comes again ends the sign-in at
// once. The real program is tried in tests/browser/library.

import { base64url, exportJWK, generateKeyPair, type JWTPayload, SignJWT } from "jose";
import { createHallkeep, type Options } from "../src/index.ts";
import { memoryStore } from "../src/store.ts";

export const ISSUER = "https://login.example.com";
export const APP = "https://app.example.com";
export const CLIENT = "app-one";
export const SECRET = base64url.encode(new Uint8Array(32).fill(7));
export const PERSON = { sub: "person-1", name: "Robin Vega", email: "robin@example.com", email_verified: true };

const made = await generateKeyPair("RS256");
const other = await generateKeyPair("RS256");
const jwk = { ...(await exportJWK(made.publicKey)), kid: "one", alg: "RS256", use: "sig" };

const now = () => Math.floor(Date.now() / 1000);

export async function sign(typ: string, claims: Record<string, unknown>, key = made.privateKey): Promise<string> {
  return new SignJWT({ iss: ISSUER, aud: CLIENT, sub: PERSON.sub, iat: now(), exp: now() + 300, jti: crypto.randomUUID(), ...claims })
    .setProtectedHeader({ alg: "RS256", typ, kid: "one" })
    .sign(key);
}

/** Signed by a key that Hallkeep does not publish. */
export const forged = (typ: string, claims: Record<string, unknown>) => sign(typ, claims, other.privateKey);

export class Fake {
  /** What an ID token says over what it says by itself. */
  idToken: JWTPayload = {};
  issuerSays = ISSUER;
  /** Signs ID tokens with a key that is not published. */
  forges = false;
  /** How long an access token holds, in seconds. */
  holds = 300;
  givesRefresh = true;
  /** While set, the token endpoint answers with this status. */
  down: number | undefined;
  /** Waited for before a refresh is answered. */
  wait: Promise<void> | undefined;
  refreshes = 0;
  private readonly codes = new Map<string, { nonce: string; challenge: string; sid: string }>();
  /** Each refresh token and whether it was used, by sign-in. */
  private readonly families = new Map<string, Map<string, boolean>>();

  fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const request = new Request(input, init);
    const url = new URL(request.url);
    if (url.pathname === "/.well-known/openid-configuration") {
      return Response.json({
        issuer: this.issuerSays,
        authorization_endpoint: `${ISSUER}/oauth/authorize`,
        token_endpoint: `${ISSUER}/oauth/token`,
        userinfo_endpoint: `${ISSUER}/oauth/userinfo`,
        jwks_uri: `${ISSUER}/oauth/keys`,
        end_session_endpoint: `${ISSUER}/oauth/sign-out`,
        response_types_supported: ["code"],
        subject_types_supported: ["public"],
        id_token_signing_alg_values_supported: ["RS256"],
        authorization_response_iss_parameter_supported: true,
      });
    }
    if (url.pathname === "/oauth/keys") return Response.json({ keys: [jwk] });
    if (url.pathname === "/oauth/userinfo") return Response.json(PERSON);
    if (url.pathname === "/oauth/token") return this.token(new URLSearchParams(await request.text()));
    return new Response(null, { status: 404 });
  }) as typeof globalThis.fetch;

  /** Every sign-in ends, as when access is taken away. */
  end() {
    this.families.clear();
  }

  /** What Hallkeep sends the browser back with, for the address that the app sent it to. */
  authorize(to: string): URL {
    const asked = new URL(to).searchParams;
    const code = crypto.randomUUID();
    this.codes.set(code, { nonce: asked.get("nonce")!, challenge: asked.get("code_challenge")!, sid: crypto.randomUUID() });
    const back = new URL(asked.get("redirect_uri")!);
    back.search = new URLSearchParams({ code, state: asked.get("state")!, iss: ISSUER }).toString();
    return back;
  }

  private async token(sent: URLSearchParams): Promise<Response> {
    if (this.down) return Response.json({ error: "temporarily_unavailable" }, { status: this.down });
    const refuse = () => Response.json({ error: "invalid_grant" }, { status: 400 });
    if (sent.get("grant_type") === "authorization_code") {
      const begun = this.codes.get(sent.get("code")!);
      this.codes.delete(sent.get("code")!);
      if (!begun) return refuse();
      const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(sent.get("code_verifier")!));
      if (base64url.encode(new Uint8Array(hash)) !== begun.challenge) return refuse();
      this.families.set(begun.sid, new Map());
      return this.tokens(begun.sid, { nonce: begun.nonce });
    }
    await this.wait;
    this.refreshes++;
    const token = sent.get("refresh_token")!;
    const [sid] = [...this.families].find(([, tokens]) => tokens.has(token)) ?? [];
    if (!sid) return refuse();
    const family = this.families.get(sid)!;
    if (family.get(token)) {
      this.families.delete(sid);
      return refuse();
    }
    family.set(token, true);
    return this.tokens(sid, {});
  }

  private async tokens(sid: string, more: JWTPayload): Promise<Response> {
    const refresh = crypto.randomUUID();
    this.families.get(sid)!.set(refresh, false);
    return Response.json({
      access_token: await sign("at+jwt", { sid, scope: "openid email", exp: now() + this.holds }),
      token_type: "Bearer",
      expires_in: this.holds,
      id_token: await (this.forges ? forged : sign)("JWT", { sid, ...more, ...this.idToken }),
      ...(this.givesRefresh ? { refresh_token: refresh } : {}),
    });
  }
}

/** A browser as far as cookies go. */
export class Browser {
  readonly jar = new Map<string, string>();

  request(path: string, init: RequestInit & { headers?: Record<string, string> } = {}): Request {
    const cookie = [...this.jar].map(([name, value]) => `${name}=${value}`).join("; ");
    return new Request(new URL(path, APP), { ...init, headers: { ...(cookie ? { cookie } : {}), ...init.headers } });
  }

  take(response: Response): Response {
    for (const line of response.headers.getSetCookie()) {
      const [pair, ...rest] = line.split("; ");
      const at = pair!.indexOf("=");
      const name = pair!.slice(0, at);
      if (rest.includes("Max-Age=0")) this.jar.delete(name);
      else this.jar.set(name, pair!.slice(at + 1));
    }
    return response;
  }
}

export function setUp(more: Partial<Options> = {}) {
  const fake = new Fake();
  const store = memoryStore();
  const options: Options = {
    issuer: ISSUER,
    clientId: CLIENT,
    clientSecret: "s3cret",
    url: APP,
    secret: SECRET,
    store,
    fetch: fake.fetch,
    ...more,
  };
  const app = createHallkeep(options);
  const browser = new Browser();

  const handle = async (request: Request) => browser.take((await app.handle(request))!);
  /** To where the app sends the browser at Hallkeep. */
  const begin = async (returnTo?: string) => (await handle(browser.request(app.signInPath(returnTo)))).headers.get("location")!;
  const finish = (back: URL) => handle(browser.request(back.href));
  const signIn = async (returnTo?: string) => finish(fake.authorize(await begin(returnTo)));
  const session = () => app.session(browser.request("/"));
  const signOut = (headers: Record<string, string> = { "sec-fetch-site": "same-origin" }) =>
    handle(browser.request(app.signOutPath, { method: "POST", headers }));
  const logout = async (token: string) =>
    (await app.handle(new Request(`${APP}/auth/backchannel`, { method: "POST", body: new URLSearchParams({ logout_token: token }) })))!;

  return { app, fake, store, browser, options, handle, begin, finish, signIn, session, signOut, logout };
}
