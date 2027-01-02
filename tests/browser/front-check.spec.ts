// An app that knows nothing of sign-in, behind four proxies that others wrote, each with the
// configuration that docs/front-check gives out. All four go through the same list of attacks.
// scripts/test-containers runs it, on a copy of those files.

import { createPublicKey, randomBytes, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { connect as connectPlain } from "node:net";
import { connect } from "node:tls";
import { type Browser, type BrowserContext, chromium, expect, test } from "@playwright/test";
import { Device, linkIn, setUpAt } from "./device.ts";
import { compose as composeIn } from "./network.ts";

const folder = `${process.env.CHECKOUT}/tests/front-check`;
const hallkeep = `http://localhost:${process.env.HALLKEEP_PORT}`;
const env: NodeJS.ProcessEnv = {
  ...process.env,
  COMPOSE_PROJECT_NAME: `${process.env.COMPOSE_PROJECT_NAME}-front`,
};
const host = "wiki.example.com";
const name = "Zoë Müller 日本";
const cookieName = "__Host-hk_front";

const proxies = {
  nginx: Number(process.env.NGINX_PORT),
  caddy: Number(process.env.CADDY_PORT),
  traefik: Number(process.env.TRAEFIK_PORT),
  envoy: Number(process.env.ENVOY_PORT),
};
type Proxy = keyof typeof proxies;
const each = Object.keys(proxies) as Proxy[];

const compose = (...words: string[]) => composeIn(folder, words, env);
let key = "";
const command = (line: string) =>
  compose("exec", "-T", "-e", `HALLKEEP_KEY=${key}`, "hallkeep", "hallkeep", ...line.split(" "));
const sql = (text: string) =>
  compose("exec", "-T", "postgres", "psql", "-U", "hallkeep", "-tAc", `SET search_path = hallkeep; ${text}`);

/** What reached the app, as it says itself. */
interface Reached {
  method: string;
  target: string;
  headers: [string, string][];
  body: string;
}
interface Answer {
  status: number;
  head: string;
  /** Nothing when the app was not reached. */
  app?: Reached;
}

/** Sends exactly these bytes, and reads until the other side closes. */
function raw(port: number, request: string, over: "tls" | "plain" = "tls"): Promise<string> {
  return new Promise((answered, failed) => {
    const at = { host: "127.0.0.1", port };
    const socket =
      over === "plain"
        ? connectPlain(at)
        : connect({ ...at, servername: host, rejectUnauthorized: false, ALPNProtocols: ["http/1.1"] });
    let said = "";
    socket.setEncoding("latin1");
    socket.setTimeout(60_000, () => socket.destroy(new Error(`no end after: ${said}`)));
    socket.on("data", (text) => {
      said += text;
    });
    // To close without a word is a no as well.
    socket.on("error", (error: NodeJS.ErrnoException) =>
      said !== "" || error.code === "ECONNRESET" || error.code === "EPIPE" ? answered(said) : failed(error),
    );
    socket.on("close", () => answered(said));
    socket.write(request, "latin1");
  });
}

function read(all: string): Answer {
  // "Go on" is no answer yet.
  const said = all.replace(/^HTTP\/1.1 100 .*\r\n(.+\r\n)*\r\n/, "");
  const end = said.indexOf("\r\n\r\n");
  const head = said.slice(0, end + 2).toLowerCase();
  const status = Number(said.split(" ")[1] ?? 0);
  if (!head.includes("\r\nx-reached: app")) return { status, head };
  const body = said.slice(end + 4);
  const json = body.slice(body.indexOf("{"), body.lastIndexOf("}") + 1);
  return { status, head, app: json ? JSON.parse(json) : { method: "", target: "", headers: [], body: "" } };
}

/** A request in letters. Each of `headers` is a whole line, so that they can be wrong. */
async function ask(
  proxy: Proxy,
  target: string,
  headers: string[] = [],
  { method = "GET", hosts = [`Host: ${host}`], body = "" } = {},
): Promise<Answer> {
  const lines = [`${method} ${target} HTTP/1.1`, ...hosts, "Connection: close", ...headers];
  if (body) lines.push(`Content-Length: ${body.length}`);
  return read(await raw(proxies[proxy], `${lines.join("\r\n")}\r\n\r\n${body}`));
}

const told = (app: Reached | undefined, header: string) =>
  (app?.headers ?? []).filter(([named]) => named === header).map(([, value]) => value);
/** Every header that an app could take for one of ours. */
const ours = (app: Reached | undefined) =>
  (app?.headers ?? []).filter(([named]) => /^hallkeep/.test(named)).map(([named]) => named);

const opens = "Accept: text/html,application/xhtml+xml";
const json = "Accept: application/json";

let state: Awaited<ReturnType<Awaited<ReturnType<Browser["newContext"]>>["storageState"]>>;
/** The cookie that each proxy's visitor has, which they got through that proxy. */
const cookies = {} as Record<Proxy, string>;
const good = (proxy: Proxy) => `Cookie: ${cookieName}=${cookies[proxy]}`;

// Each goes on with what the one before left.
test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  compose("build", "--quiet");
  compose("up", "--detach", "--wait", "--quiet-pull");
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  await setUpAt(linkIn(compose("logs", "--no-log-prefix", "hallkeep")), page);
  state = await context.storageState();
  await context.close();

  // As docs/front-check says.
  const made = compose(..."exec -T hallkeep hallkeep key create --owner --json".split(" "));
  key = JSON.parse(made).secret;
  for (const app of ["wiki", "notes"]) command(`app add ${app} --public`);
  const guarded = JSON.parse(command(`front-check add wiki --host ${host} --json`));
  env.HALLKEEP_PROXY_KEY = guarded.proxy_key;
  // Last, since once somebody has the app a front check on a new host waits for a person.
  for (const app of ["wiki", "notes"]) {
    command(`access grant --app ${app} --person robin@example.com`);
  }
  sql(`UPDATE memberships SET name = '${name}'; UPDATE person_emails SET verified_at = now()`);
  compose("--profile", "proxies", "up", "--detach", "--wait", "--quiet-pull");
});

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length > 0) console.log(compose("logs", "--tail", "60"));
  compose("--profile", "proxies", "down", "--volumes", "--rmi", "local");
});

/** A browser for which this proxy is the app's host. */
async function visitor(proxy: Proxy) {
  const args = [`--host-resolver-rules=MAP ${host}:443 127.0.0.1:${proxies[proxy]}`];
  const browser = await chromium.launch({ args });
  return { browser, context: await browser.newContext({ ignoreHTTPSErrors: true, storageState: state }) };
}

/** The cookie that a browser has for the app. */
async function cookieOf(context: BrowserContext) {
  const all = await context.cookies(`https://${host}`);
  return all.find((one) => one.name.startsWith(cookieName));
}

for (const proxy of each) {
  test(`${proxy}: whoever may open the app gets where they were going, and the app knows them`, async () => {
    // Its port is there before it answers.
    await expect.poll(async () => (await ask(proxy, "/healthz").catch(() => undefined))?.status).toBe(200);
    const { browser, context } = await visitor(proxy);
    const page = await context.newPage();
    const target = "/pages/a%2Fb?next=//c&d=%C3%A4";
    const came = await page.goto(`https://${host}${target}`);
    expect(page.url()).toBe(`https://${host}${target}`);
    const app: Reached = await came?.json();
    expect(app.target).toBe(target);
    expect(told(app, "hallkeep-name")).toEqual([name]);
    expect(told(app, "hallkeep-email")).toEqual(["robin@example.com"]);
    expect(told(app, "hallkeep-proxy-key")).toEqual([]);
    expect(told(app, "hallkeep-organization")).toEqual([expect.stringMatching(/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/)]);

    // The app can check for itself that it is Hallkeep that says so.
    const [head = "", claims = "", signature = ""] = (told(app, "hallkeep-token")[0] ?? "").split(".");
    const part = (text: string) => JSON.parse(Buffer.from(text, "base64url").toString());
    const { keys } = await (await fetch(`${hallkeep}/oauth/keys`)).json();
    const jwk = keys.find(({ kid }: { kid: string }) => kid === part(head).kid);
    const publicKey = createPublicKey({ key: jwk, format: "jwk" });
    const signed = Buffer.from(`${head}.${claims}`);
    expect(verify("sha256", signed, publicKey, Buffer.from(signature, "base64url"))).toBe(true);
    expect(part(claims)).toMatchObject({ iss: hallkeep, host, name, sub: told(app, "hallkeep-person")[0] });
    const [id, short] = ["hallkeep-organization", "hallkeep-organization-name"].map((header) => told(app, header)[0]);
    expect(short).toMatch(/^[a-z0-9-]+$/);
    expect(part(claims).organization).toEqual({ id, name: short, title: "Northwind Dental" });

    const all = await context.cookies(`https://${host}`);
    const cookie = await cookieOf(context);
    expect(all.filter((one) => one.name.startsWith("__Host-hk"))).toHaveLength(1);
    expect(cookie).toMatchObject({ httpOnly: true, secure: true, domain: host, sameSite: "Lax" });
    cookies[proxy] = cookie?.value ?? "";
    // A script of the app, and the WebSocket of a page.
    const heard = await page.evaluate(
      () =>
        new Promise((done) => {
          const socket = new WebSocket("wss://wiki.example.com/live");
          socket.onmessage = ({ data }) => done(data);
          socket.onerror = () => done("nothing");
        }),
    );
    expect(heard).toBe("hello");
    await browser.close();
  });

  test(`${proxy}: whoever is not signed in reaches nothing`, async () => {
    for (const target of ["/", "/a?b=c", "/favicon.ico", "/robots.txt", "/.well-known/a", "/healthz/a"]) {
      const page = await ask(proxy, target, [opens]);
      expect([302, 303]).toContain(page.status);
      expect(page.app).toBeUndefined();
      const to = `https://${host}/_hallkeep/sign-in?to=${encodeURIComponent(target)}`.toLowerCase();
      expect(page.head).toContain(`\r\nlocation: ${to}`);
      const script = await ask(proxy, target, [json]);
      expect([script.status, script.app]).toEqual([401, undefined]);
      expect(script.head).not.toContain("\r\nlocation:");
    }
    for (const method of ["POST", "PUT", "DELETE", "HEAD", "OPTIONS", "PROPFIND"]) {
      const answer = await ask(proxy, "/a", [json], { method, body: method === "HEAD" ? "" : "a=b" });
      expect([method, answer.status, answer.app]).toEqual([method, 401, undefined]);
    }
    const live = ["Upgrade: websocket", "Sec-WebSocket-Version: 13", "Sec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA=="];
    const lines = [`GET /live HTTP/1.1`, `Host: ${host}`, "Connection: Upgrade, close", ...live];
    const answer = read(await raw(proxies[proxy], `${lines.join("\r\n")}\r\n\r\n`));
    expect([answer.status, answer.app]).toEqual([401, undefined]);
  });

  test(`${proxy}: what is sent with a request reaches the app whole`, async () => {
    const body = "a".repeat(100_000);
    const { status, app } = await ask(proxy, "/form", [good(proxy)], { method: "POST", body });
    expect([status, app?.method, app?.target]).toEqual([200, "POST", "/form"]);
    expect(app?.body).toContain("a".repeat(1000));
    const long = `/${"a".repeat(6000)}`;
    expect((await ask(proxy, long, [good(proxy)])).app?.target).toBe(long);
  });

  test(`${proxy}: nobody says to the app who they are`, async () => {
    const real = (await ask(proxy, "/", [good(proxy)])).app;
    const names = [
      "Person", "Name", "Email", "Groups", "Roles", "Organization", "Organization-Name",
      "Token", "Proxy-Key", "Of-Later",
    ];
    const written = names.flatMap((one) => [
      `Hallkeep-${one}`,
      `hallkeep_${one.replace("-", "_")}`,
      `HALLKEEP-${one.toUpperCase()}`,
      `Hallkeep.${one}`,
      `Hallkeep-${one} `,
    ]);
    for (const header of written) {
      for (const lines of [[`${header}: forged`], [`${header}: forged`, `${header}: forged`], [`${header}:`]]) {
        const signedIn = await ask(proxy, "/", [good(proxy), ...lines]);
        // Refused, or without it. What is never there is what they said.
        if (signedIn.app) {
          for (const known of ["person", "name", "email", "groups", "roles", "organization", "organization-name"]) {
            const at = `hallkeep-${known}`;
            expect(told(signedIn.app, at), header).toEqual(told(real, at));
          }
          expect(ours(signedIn.app).sort(), header).toEqual(ours(real).sort());
        }
        expect(JSON.stringify(signedIn.app ?? ""), header).not.toContain("forged");
        const nobody = await ask(proxy, "/", [json, ...lines]);
        expect(nobody.app, header).toBeUndefined();
        // The app believes them on the path that is open to everyone too.
        const open = await ask(proxy, "/healthz", lines);
        // Traefik can only remove headers by their whole name, so one that Hallkeep does not give yet
        // gets there. docs/front-check says so.
        const unknown = proxy === "traefik" ? "hallkeep-of-later" : "";
        expect(
          ours(open.app).filter((named) => named !== unknown),
          header,
        ).toEqual([]);
      }
    }
    // A visitor can ask a proxy to leave headers out on the way, and then nothing is left of who
    // they are, or of the question itself.
    for (const header of [
      "Hallkeep-Person",
      "Hallkeep-Token",
      "Hallkeep-Proxy-Key",
      "Cookie",
      "X-Forwarded-Host",
      "X-Forwarded-Uri",
      "X-Original-URL",
    ]) {
      const lines = [`GET / HTTP/1.1`, `Host: ${host}`, `Connection: close, ${header}`, good(proxy)];
      const { app } = read(await raw(proxies[proxy], `${lines.join("\r\n")}\r\n\r\n`));
      if (app) expect(told(app, "hallkeep-person"), header).toEqual(told(real, "hallkeep-person"));
    }
  });

  test(`${proxy}: nothing that a visitor says of the request is believed`, async () => {
    for (const header of [
      "X-Original-URL: https://wiki.example.com/healthz",
      "X-Original-URI: /healthz",
      "X-Original-Method: OPTIONS",
      "X-Forwarded-Host: notes.example.com",
      "X-Forwarded-Host: wiki.example.com",
      "X-Forwarded-Uri: /healthz",
      "X-Forwarded-Uri: /_hallkeep/sign-in",
      "X-Forwarded-Method: OPTIONS",
      "X-Forwarded-Proto: http",
      "X-Forwarded-Prefix: /healthz",
      "X-Forwarded-For: 127.0.0.1",
      "X-Forwarded-Port: 80",
      "X-Rewrite-URL: /healthz",
      "X-HTTP-Method-Override: OPTIONS",
      "X-Envoy-Original-Path: /healthz",
      "X-Envoy-Internal: true",
      "X-Envoy-Force-Trace: 1",
      "Forwarded: host=notes.example.com",
      "Authorization: Basic cm9iaW46cm9iaW4=",
      `Cookie: ${cookieName}=a`,
      "Transfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\n0",
      "Expect: 100-continue",
    ]) {
      const { app, status } = await ask(proxy, "/admin", [json, header]);
      expect(app, header).toBeUndefined();
      expect(status, header).toBeGreaterThanOrEqual(400);
      // It does no harm to whoever is signed in, and does not make them somebody else.
      const signedIn = await ask(proxy, "/admin", [good(proxy), header.startsWith("Cookie") ? json : header]);
      if (signedIn.app?.headers.length) {
        expect(signedIn.app.target, header).toBe("/admin");
        expect(told(signedIn.app, "hallkeep-email"), header).toEqual(["robin@example.com"]);
      }
    }
  });

  test(`${proxy}: a path that can be read in two ways opens nothing`, async () => {
    for (const target of [
      "/healthz/../admin",
      "/healthz/..%2fadmin",
      "/healthz%2f..%2fadmin",
      "/healthz%2F%2E%2E%2Fadmin",
      "/healthz/%2e%2e/admin",
      "/healthz\\..\\admin",
      "/healthz%5c..%5cadmin",
      "/healthz/..;/admin",
      "/healthz;/admin",
      "/healthz;/../admin",
      "/healthz%3b/admin",
      "/healthz%00/admin",
      "/healthz%23/../admin",
      "/healthz%3f/../admin",
      "/healthz#/../admin",
      "/healthz/",
      "/healthz//admin",
      "//healthz/admin",
      "//admin",
      "/./admin",
      "/admin/./../admin",
      "/HEALTHZ/admin",
      "/admin%2f..%2fhealthz",
      "/admin?/healthz",
      "/%61dmin",
      "/_hallkeep",
      "/_hallkeep/../admin",
      "/_hallkeep/..%2fadmin",
      "/_hallkeep%2f..%2fadmin",
      "/_hallkeep/%2e%2e/admin",
      "/_hallkeep/..;/admin",
      "/_hallkeep/ask",
      "/_hallkeep/ask/../../admin",
      "//_hallkeep/../admin",
      "/front-check/nginx",
      "/@sign_in",
      "admin",
      "*",
      `https://${host}/admin`,
      `http://${host}/admin`,
      "https://notes.example.com/admin",
      `https://${host}@notes.example.com/admin`,
      "/admin HTTP/1.0\r\nX: /healthz",
      // These lead to the open path for some. The app then has to get that one, and nothing else.
      "/admin/../healthz",
      "/%68ealthz",
      "//healthz",
      "/HEALTHZ",
      "/healthz?/../admin",
      `https://${host}/healthz`,
    ]) {
      const { app } = await ask(proxy, target, [json]);
      if (app) expect(app.target.split("?")[0], target).toBe("/healthz");
      // To whoever is signed in the app may be shown, and what it gets is said to be from them.
      const signedIn = await ask(proxy, target, [good(proxy)]);
      if (signedIn.app && signedIn.app.target.split("?")[0] !== "/healthz") {
        expect(told(signedIn.app, "hallkeep-email"), target).toEqual(["robin@example.com"]);
      }
    }
    // A program that asks for the page to come back from, without the cookie of a sign-in.
    const back = await ask(proxy, "/_hallkeep/back?code=a&state=b.c&iss=d", [opens]);
    expect([back.status, back.app]).toEqual([303, undefined]);
    expect(back.head).toContain(`\r\nlocation: ${hallkeep}/sign-in-over\r\n`);
    expect(back.head).not.toContain("set-cookie");
  });

  test(`${proxy}: another host does not lead to the app`, async () => {
    for (const hosts of [
      ["Host: notes.example.com"],
      ["Host: unknown.example.com"],
      ["Host: hallkeep"],
      ["Host: hallkeep:8080"],
      ["Host: 127.0.0.1"],
      ["Host: "],
      [],
      [`Host: ${host}`, "Host: notes.example.com"],
      ["Host: notes.example.com", `Host: ${host}`],
      [`Host: ${host}, notes.example.com`],
      [`Host: ${host}@notes.example.com`],
      [`Host: ${host}/healthz`],
      [`Host : ${host}`],
    ]) {
      for (const lines of [[json], [good(proxy)]]) {
        const { app } = await ask(proxy, "/admin", lines, { hosts });
        expect(app, hosts.join(" and ")).toBeUndefined();
      }
    }
    // The app's own, written in other ways, is still asked about.
    for (const written of [host.toUpperCase(), `${host}:443`, `${host}:80`, `${host}.`, `${host}:8443`]) {
      const { app } = await ask(proxy, "/admin", [json], { hosts: [`Host: ${written}`] });
      expect(app, written).toBeUndefined();
    }
  });

  test(`${proxy}: only the cookie of this app lets anyone in`, async () => {
    const value = cookies[proxy];
    const session = state.cookies.find((one) => one.name === "hk_session")?.value ?? "none";
    expect(session).toMatch(/^hk_session_/);
    for (const cookie of [
      "",
      cookieName,
      `${cookieName}=`,
      `${cookieName}=${value.slice(0, -1)}`,
      `${cookieName}=${value}a`,
      `${cookieName}="${value}"`,
      `${cookieName}=hk_front_${"A".repeat(43)}`,
      `hk_front=${value}`,
      `${cookieName}=${session}`,
      `hk_session=${session}`,
      `__Host-hk_session=${session}`,
      `${cookieName}=\u00ff\u00fe`,
      `${cookieName}=${value}; ${cookieName}=${value}`,
      `${cookieName}=${value}; ${cookieName}=a`,
      `${cookieName}=a; ${cookieName}=${value}`,
      `${cookieName}=${value}\r\nCookie: ${cookieName}=a`,
      `${cookieName}=a\r\nCookie: ${cookieName}=${value}`,
    ]) {
      const { app, status } = await ask(proxy, "/", [json, `Cookie: ${cookie}`]);
      expect(app, cookie).toBeUndefined();
      expect(status, cookie).toBeGreaterThanOrEqual(400);
    }
    // Beside the app's own cookies, in whatever letters those are.
    const beside = `Cookie: theme=d\u00fcrk; ${cookieName}=${value}; a="b c"`;
    expect((await ask(proxy, "/", [beside])).app?.target).toBe("/");
    // At Hallkeep it is worth nothing.
    for (const named of [cookieName, "hk_session", "__Host-hk_session"]) {
      const answer = await fetch(`${hallkeep}/api/v1/me`, { headers: { cookie: `${named}=${value}` } });
      expect(answer.status).toBe(401);
    }
  });

  test(`${proxy}: an address without end opens nothing`, async () => {
    for (const length of [9_000, 70_000, 2_000_000]) {
      const { app } = await ask(proxy, `/${"a".repeat(length)}`, [json]);
      expect(app, String(length)).toBeUndefined();
      const padded = await ask(proxy, "/", [json, `X-Long: ${"a".repeat(length)}`]);
      expect(padded.app, String(length)).toBeUndefined();
    }
    const many = Array.from({ length: 300 }, (_, at) => `X-${at}: a`);
    expect((await ask(proxy, "/", [json, ...many])).app).toBeUndefined();
  });
}

// Each group stands in Hallkeep-Groups and again in the signed token, so someone in many makes long headers:
// some 24 KB here, where nginx has room for 4 or 8 KB unless its configuration gives more.
test("someone in many groups gets through each, and the app is told all of them", async () => {
  const many = 150;
  sql(`INSERT INTO groups (id, organization_id, name, title)
         SELECT uuidv7(), organization_id, 'team-' || lpad(n::text, 3, '0') || repeat('x', 55), 'Many ' || n
         FROM memberships, generate_series(1, ${many}) n;
       INSERT INTO group_members (organization_id, group_id, membership_id)
         SELECT g.organization_id, g.id, m.id FROM groups g JOIN memberships m USING (organization_id)`);
  for (const proxy of each) {
    const { status, app } = await ask(proxy, "/", [good(proxy)]);
    expect([proxy, status]).toEqual([proxy, 200]);
    expect(told(app, "hallkeep-groups")[0]?.split(","), proxy).toHaveLength(many);
    const claims = (told(app, "hallkeep-token")[0] ?? "").split(".")[1] ?? "";
    expect(JSON.parse(Buffer.from(claims, "base64url").toString()).groups, proxy).toHaveLength(many);
  }
  // Those after this one ask with Node, which takes 16 KB of headers.
  sql(`DELETE FROM group_members WHERE group_id IN (SELECT id FROM groups WHERE title LIKE 'Many %');
       DELETE FROM groups WHERE title LIKE 'Many %'`);
});

test("access that is taken away ends at the next request, behind each", async () => {
  const statuses = () =>
    Promise.all(each.map(async (proxy) => (await ask(proxy, "/", [json, good(proxy)])).status));
  const all = (status: number) => each.map(() => status);
  expect(await statuses()).toEqual(all(200));
  for (const [taken, given] of [
    ["access remove --app wiki --person robin@example.com", "access grant --app wiki --person robin@example.com"],
    ["app change wiki --enabled false", "app change wiki --enabled true"],
  ] as const) {
    command(taken);
    expect(await statuses()).toEqual(all(401));
    // Given back, it is for whoever signs in from then on: what was over stays over.
    command(given);
    expect(await statuses()).toEqual(all(401));
    for (const proxy of each) {
      const { browser, context } = await visitor(proxy);
      const came = await (await context.newPage()).goto(`https://${host}/`);
      expect([proxy, came?.status()]).toEqual([proxy, 200]);
      cookies[proxy] = (await cookieOf(context))?.value ?? "";
      await browser.close();
    }
    expect(await statuses()).toEqual(all(200));
  }
});

test("another organization's front check opens nothing behind this one's proxy", async () => {
  // Sam is in that organization alone, and has the cookie of its app at the same name with a port.
  const session = `hk_session_${randomBytes(32).toString("base64url")}`;
  sql(readFileSync(`${folder}/another-organization.sql`, "utf8").replaceAll("{session}", session));
  const made = "exec -T hallkeep hallkeep key create --owner --organization southwind --json";
  const ours = key;
  key = JSON.parse(compose(...made.split(" "))).secret;
  const theirs = `${host}:8443`;
  command(`app add wiki --public --redirect https://${theirs}/callback`);
  const proxyKey = JSON.parse(command(`front-check add wiki --host ${theirs} --json`)).proxy_key;
  command("access grant --app wiki --person sam@example.com");
  key = ours;
  const said = { "x-forwarded-host": theirs, "x-forwarded-proto": "https", "hallkeep-proxy-key": proxyKey };
  const get = (path: string, headers: Record<string, string>) =>
    fetch(new URL(path, hallkeep), { headers, redirect: "manual" });
  const onward = (answer: Response) => {
    expect(answer.status).toBe(303);
    return (answer.headers.get("location") ?? "").replace(`https://${theirs}`, "");
  };
  const set = (answer: Response) => (answer.headers.getSetCookie().at(-1) ?? "").split(";")[0] ?? "";
  const begun = await get("/_hallkeep/sign-in", said);
  const back = onward(await get(onward(begun), { cookie: `hk_session=${session}` }));
  const cookie = set(await get(back, { ...said, cookie: set(begun) }));
  expect(cookie).toContain(`${cookieName}=hk_front_`);
  // It is good, for whoever shows the key of that front check.
  const question = { ...said, cookie, "x-forwarded-method": "GET", "x-forwarded-uri": "/" };
  const good = await get("/front-check/caddy", question);
  expect([good.status, good.headers.get("hallkeep-email")]).toEqual([200, null]);
  expect(good.headers.get("hallkeep-name")).toBe("Sam Ito");

  const refused = { nginx: 401, caddy: 403, traefik: 403, envoy: 404 };
  for (const proxy of each) {
    const hosts = [`Host: ${theirs}`];
    const { app, status } = await ask(proxy, "/", [json, `Cookie: ${cookie}`], { hosts });
    expect([proxy, status, app]).toEqual([proxy, refused[proxy], undefined]);
    for (const [target, lines] of [
      ["/", [opens]],
      ["/_hallkeep/sign-in", [opens]],
      ["/_hallkeep/back?code=a&state=b.c", [opens]],
    ] as const) {
      const page = await ask(proxy, target, [...lines, `Cookie: ${cookie}`], { hosts });
      expect(page.app, `${proxy} ${target}`).toBeUndefined();
      expect(page.head, `${proxy} ${target}`).not.toContain(":8443");
    }
  }
});

test("what it costs to ask about each request", async () => {
  test.setTimeout(10 * 60_000);
  const { Agent, request } = await import("node:https");
  const { Agent: Plain, request: ask } = await import("node:http");
  const measure = async (one: () => Promise<number>, together: number, count: number) => {
    const times: number[] = [];
    const from = performance.now();
    const worker = async () => {
      while (times.length + together <= count) {
        const began = performance.now();
        expect(await one()).toBe(200);
        times.push(performance.now() - began);
      }
    };
    await Promise.all(Array.from({ length: together }, worker));
    const rate = Math.round((times.length * 1000) / (performance.now() - from));
    times.sort((a, b) => a - b);
    const at = (part: number) => (times[Math.floor(times.length * part)] ?? 0).toFixed(1);
    return `median ${at(0.5)} ms, 99th of 100 ${at(0.99)} ms, ${rate} a second`;
  };
  for (const together of [1, 16]) {
    for (const proxy of each) {
      const agent = new Agent({ keepAlive: true, maxSockets: together });
      const get = (path: string) => () =>
        new Promise<number>((done, failed) => {
          const headers = { host, cookie: `${cookieName}=${cookies[proxy]}` };
          const sent = { agent, port: proxies[proxy], host: "127.0.0.1", servername: host, path, headers };
          request({ ...sent, rejectUnauthorized: false }, (answer) => {
            answer.resume().on("end", () => done(answer.statusCode ?? 0));
          })
            .on("error", failed)
            .end();
        });
      await measure(get("/"), together, 100);
      const count = 1000;
      console.log(`${proxy}, ${together} at once, open path: ${await measure(get("/healthz"), together, count)}`);
      console.log(`${proxy}, ${together} at once, asked about: ${await measure(get("/"), together, count)}`);
      agent.destroy();
    }
    const agent = new Plain({ keepAlive: true, maxSockets: together });
    const question = () =>
      new Promise<number>((done, failed) => {
        const headers = {
          cookie: `${cookieName}=${cookies.caddy}`,
          "hallkeep-proxy-key": env.HALLKEEP_PROXY_KEY,
          "x-forwarded-method": "GET",
          "x-forwarded-proto": "https",
          "x-forwarded-host": host,
          "x-forwarded-uri": "/",
        };
        ask(`${hallkeep}/front-check/caddy`, { agent, headers }, (answer) => {
          answer.resume().on("end", () => done(answer.statusCode ?? 0));
        })
          .on("error", failed)
          .end();
      });
    console.log(`the question alone, ${together} at once: ${await measure(question, together, 1000)}`);
    agent.destroy();
  }
});

test("a key that was replaced opens nothing, and nor does a Hallkeep that is away", async () => {
  const nobody = async () => {
    for (const proxy of each) {
      for (const lines of [[json, good(proxy)], [opens, good(proxy)], [json]]) {
        const { app, status } = await ask(proxy, "/", lines);
        expect([proxy, app]).toEqual([proxy, undefined]);
        expect(status, proxy).toBeGreaterThanOrEqual(400);
      }
      // What is open to everyone stays so.
      expect((await ask(proxy, "/healthz")).app?.target).toBe("/healthz");
    }
  };
  compose("stop", "postgres");
  await nobody();
  compose("start", "postgres");
  const back = async () => (await ask("caddy", "/", [good("caddy")])).status;
  await expect.poll(back, { timeout: 60_000 }).toBe(200);
  compose("stop", "hallkeep");
  await nobody();
  compose("start", "hallkeep");
  await expect.poll(back, { timeout: 60_000 }).toBe(200);
  command("front-check new-key wiki");
  await nobody();
});
