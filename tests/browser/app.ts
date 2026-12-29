// An app that signs people in with Hallkeep, as one that knows only the issuer would.

import { createHash, createPublicKey, randomBytes, verify } from "node:crypto";
import { once } from "node:events";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Hallkeep } from "./hallkeep.ts";

interface Settings {
  issuer: string;
  client_id: string;
  client_secret: string;
}

/** What the app remembers of each sign-in that it began, by its `state`. */
interface Begun {
  verifier: string;
  nonce: string;
}

/** Whoever is here belongs to another organization by now than the one that the apps are from. */
export async function everybodyFromElsewhere(hallkeep: Hallkeep) {
  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    INSERT INTO organizations (id, name, title, rules)
      SELECT md5('bakery')::uuid, 'lakeside-bakery', 'Lakeside Bakery', rules
      FROM organizations WHERE name = 'northwind-dental';
    DELETE FROM access;
    DELETE FROM membership_roles;
    UPDATE memberships SET organization_id = md5('bakery')::uuid;
    SET session_replication_role = origin`);
}

/** Another organization that the same person belongs to, and through which the app is open too. */
export async function anotherOrganization({ database: db }: Hallkeep) {
  const id = crypto.randomUUID();
  await db`INSERT INTO organizations (id, name, title) VALUES (${id}, 'southwind', 'Southwind')`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
    SELECT gen_random_uuid(), ${id}, id, name, 'robin@example.com', true FROM people`;
  await db`INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
    SELECT organization_id, id, ${id} FROM apps`;
  await db`INSERT INTO access (id, organization_id, app_id, membership_id)
    SELECT gen_random_uuid(), ${id}, a.id, m.id FROM apps a, memberships m
    WHERE m.organization_id = ${id}`;
}

export class App {
  private settings: Settings | undefined;
  /** While true it does nothing with who is sent back to it, and never comes for the code. */
  deaf = false;
  /** While true it knows of people only what the ID token says, and never asks userinfo. */
  asksNothing = false;
  /** What it was told of the last who signed in, when it asked. */
  told: Record<string, unknown> = {};
  /** Of the last who signed in. */
  private idToken = "";
  private refreshToken = "";
  /** What it asks to be told. With `offline_access` in it the app gets a refresh token. */
  scope = "openid profile email";
  private readonly begun = new Map<string, Begun>();

  /** Asks for new tokens as an app at work does, and gives the status of the answer. */
  async refresh(): Promise<number> {
    const { issuer, client_id, client_secret } = this.settings as Settings;
    const answer = await fetch((await found(issuer)).token_endpoint, {
      method: "POST",
      headers: { authorization: `Basic ${btoa(`${client_id}:${client_secret}`)}` },
      body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: this.refreshToken }),
    });
    if (answer.ok) this.refreshToken = (await answer.json()).refresh_token;
    return answer.status;
  }

  private constructor(
    readonly address: string,
    private readonly server: Server,
    /** The path that people are sent back to. */
    private readonly callback: string,
  ) {}

  /** Adds an app with the command, as whoever runs Hallkeep would. Nobody has access yet. */
  static async add(hallkeep: Hallkeep, name: string): Promise<App> {
    const app = await App.listen();
    const made = JSON.parse(
      hallkeep.run(
        ...["app", "add", name, "--title", "Wiki", "--redirect", `${app.address}/callback`],
        ...["--logout", `${app.address}/bye`, "--json"],
      ),
    );
    app.use(made.settings);
    return app;
  }

  /** One that Hallkeep has not been told of: what its settings page is given comes with `use`. */
  static async listen(callback = "/callback"): Promise<App> {
    const server = createServer().listen(0, "127.0.0.1");
    await once(server, "listening");
    const { port } = server.address() as AddressInfo;
    const app = new App(`http://127.0.0.1:${port}`, server, callback);
    server.on("request", async (request, response) => {
      const url = new URL(request.url ?? "/", app.address);
      try {
        if (url.pathname === "/bye") {
          response.writeHead(200, { "content-type": "text/plain" }).end("Bye.");
          return;
        }
        const back = url.pathname === app.callback;
        if (!back && url.pathname !== "/") return response.writeHead(404).end();
        if (!back) return response.writeHead(302, { location: await app.begin(url) }).end();
        const said = app.deaf ? "Gone." : await app.finish(url.searchParams);
        response.writeHead(200, { "content-type": "text/plain" }).end(said);
      } catch (error) {
        response.writeHead(500, { "content-type": "text/plain" }).end(String(error));
      }
    });
    return app;
  }

  use(settings: Settings) {
    this.settings = settings;
  }

  /** `page` in the address comes back with the person, so that a test can tell its tabs apart. */
  private async begin(url: URL): Promise<string> {
    const { issuer, client_id } = this.settings as Settings;
    const { authorization_endpoint } = await found(issuer);
    const page = url.searchParams.get("page") ?? "first";
    const state = `${page}.${randomBytes(16).toString("base64url")}`;
    const verifier = randomBytes(32).toString("base64url");
    const nonce = randomBytes(16).toString("base64url");
    this.begun.set(state, { verifier, nonce });
    const to = new URL(authorization_endpoint);
    to.search = new URLSearchParams({
      client_id,
      redirect_uri: `${this.address}${this.callback}`,
      response_type: "code",
      scope: this.scope,
      state,
      nonce,
      code_challenge: createHash("sha256").update(verifier).digest("base64url"),
      code_challenge_method: "S256",
    }).toString();
    return to.href;
  }

  /** Where the app sends someone who signs out there. Without the token it does not say who. */
  async signOut(withToken: boolean): Promise<string> {
    const { issuer, client_id } = this.settings as Settings;
    const to = new URL((await found(issuer)).end_session_endpoint);
    const token = withToken ? { id_token_hint: this.idToken } : { client_id };
    const back = { post_logout_redirect_uri: `${this.address}/bye` };
    to.search = new URLSearchParams({ ...token, ...back }).toString();
    return to.href;
  }

  private async finish(answer: URLSearchParams): Promise<string> {
    const { issuer, client_id, client_secret } = this.settings as Settings;
    const state = answer.get("state") ?? "";
    const begun = this.begun.get(state);
    if (!begun || answer.get("iss") !== issuer) throw new Error("an answer nobody asked for");
    this.begun.delete(state);
    if (answer.has("error")) return `Refused: ${answer.get("error")}`;
    const { token_endpoint, jwks_uri, userinfo_endpoint } = await found(issuer);
    const sent = await fetch(token_endpoint, {
      method: "POST",
      headers: { authorization: `Basic ${btoa(`${client_id}:${client_secret}`)}` },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        code: answer.get("code") ?? "",
        redirect_uri: `${this.address}${this.callback}`,
        code_verifier: begun.verifier,
      }),
    });
    if (!sent.ok) throw new Error(await sent.text());
    const { id_token, access_token, refresh_token } = await sent.json();
    this.refreshToken = refresh_token ?? "";

    const [head, body, signature] = id_token.split(".");
    const read = (part: string) => JSON.parse(Buffer.from(part, "base64url").toString());
    const { keys } = await (await fetch(jwks_uri)).json();
    const key = keys.find((key: { kid: string }) => key.kid === read(head).kid);
    const right = verify(
      "sha256",
      Buffer.from(`${head}.${body}`),
      createPublicKey({ key, format: "jwk" }),
      Buffer.from(signature, "base64url"),
    );
    const claims = read(body);
    if (!right || claims.iss !== issuer || claims.aud !== client_id) throw new Error("not ours");
    if (claims.nonce !== begun.nonce) throw new Error("another sign-in's token");
    this.idToken = id_token;

    if (this.asksNothing) return claims.email ? `Hello ${claims.email}` : "No address for you.";
    const headers = { authorization: `Bearer ${access_token}` };
    const told = await (await fetch(userinfo_endpoint, { headers })).json();
    if (told.sub !== claims.sub) throw new Error("someone else's userinfo");
    this.told = told;
    return `Hello ${told.name}, on the ${state.split(".")[0]} page.`;
  }

  stop() {
    this.server.close();
    this.server.closeAllConnections();
  }
}

async function found(issuer: string) {
  return (await fetch(`${issuer}/.well-known/openid-configuration`)).json();
}
