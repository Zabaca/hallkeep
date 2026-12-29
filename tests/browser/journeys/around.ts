// Hallkeep behind https and another company's login server beside it, each at a host of its own, as browsers meet
// them. The server is one of the test's own (outside-saml.spec.ts) or a program that others wrote (../saml-servers).

import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import https from "node:https";
import { type AddressInfo, connect, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Browser, BrowserContext, Page } from "@playwright/test";
import { setUpAt } from "../device.ts";
import { expect, Hallkeep, listen } from "../hallkeep.ts";

export const OURS = "login.example.com";
/** Where an owner is once they are signed in. */
export const CONSOLE = `https://${OURS}/console/northwind-dental`;

export const press = (page: Page, name: string) =>
  page.getByRole("button", { name }).press("Enter");
export const follow = (page: Page, name: string) =>
  page.getByRole("link", { name }).press("Enter");

/** A key and its certificate, for as long as this runs. */
export function pair(name: string) {
  const folder = mkdtempSync(join(tmpdir(), "hallkeep-journey-"));
  const [key, cert] = [join(folder, "key"), join(folder, "cert")];
  const made = `req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 9 -subj /CN=${name}`;
  execFileSync("openssl", [...made.split(" "), "-keyout", key, "-out", cert], { stdio: "ignore" });
  const read = { key: readFileSync(key, "utf8"), cert: readFileSync(cert, "utf8") };
  rmSync(folder, { recursive: true });
  return read;
}

/** What the browser sent to the pages of a login, and what it was given to keep. */
export type Seen = { asked: string; cookies: boolean; site: string; sets: boolean };

/** The other servers: which hosts are theirs, and what answers there. */
export type Others = { hosts: string[]; answer: http.RequestListener };

/** An outside login by SAML as the API shows it. */
export type Login = {
  id: string;
  return_address: string;
  try_address: string;
  saml: { our_id: string };
  notes: { code: string }[];
};

/** Passes a request on to a program on this machine, and says that it came by https. */
export function passOn(
  port: number,
  ask: http.IncomingMessage,
  tell: http.ServerResponse,
  first: (said: http.IncomingMessage) => void = () => {},
) {
  const headers = { ...ask.headers, "x-forwarded-proto": "https", "x-forwarded-port": "443" };
  const to = { host: "127.0.0.1", port, method: ask.method, path: ask.url, headers };
  const on = http.request(to, (said) => {
    first(said);
    tell.writeHead(said.statusCode ?? 502, said.rawHeaders);
    said.pipe(tell);
  });
  on.on("error", () => tell.destroy());
  ask.pipe(on);
}

/** Hallkeep and the others, which browsers reach by a proxy that knows them all and nobody else. */
export class Around {
  readonly seen: Seen[] = [];
  private readonly servers: Server[] = [];
  private readonly contexts: BrowserContext[] = [];
  private proxy = "";
  private apiKey = "";
  private logins = "";

  private constructor(
    readonly hallkeep: Hallkeep,
    private readonly browser: Browser,
    private readonly complaints: string[],
  ) {}

  /** Has `goes` go through it, and takes it all down again. */
  static async walk(
    browser: Browser,
    complaints: string[],
    others: Others,
    goes: (around: Around) => Promise<void>,
  ) {
    const hallkeep = await Hallkeep.start({ HALLKEEP_PUBLIC_ADDRESS: `https://${OURS}` });
    const around = new Around(hallkeep, browser, complaints);
    try {
      await around.listen(others);
      await goes(around);
    } finally {
      await around.close();
    }
  }

  private async listen({ hosts, answer }: Others) {
    const web = pair("web");
    const ours = https.createServer(web, (ask, tell) => this.comes(ask, tell));
    const theirs = https.createServer(web, answer);
    const proxy = http.createServer((_, tell) => tell.writeHead(502).end());
    proxy.on("connect", (ask, from) => {
      const host = (ask.url ?? "").split(":")[0] ?? "";
      const to = host === OURS ? ours : hosts.includes(host) ? theirs : undefined;
      from.on("error", () => from.destroy());
      // What a browser asks its maker by itself stays on this machine.
      if (!to) return void from.end("HTTP/1.1 502 nobody\r\n\r\n");
      const on = connect((to.address() as AddressInfo).port, "127.0.0.1", () => {
        from.write("HTTP/1.1 200 there\r\n\r\n");
        from.pipe(on).pipe(from);
      });
      on.on("error", () => from.destroy());
      from.on("close", () => on.destroy());
    });
    for (const server of [ours, theirs, proxy]) {
      server.listen(0, "127.0.0.1");
      await once(server, "listening");
      this.servers.push(server);
    }
    this.proxy = `http://127.0.0.1:${(proxy.address() as AddressInfo).port}`;
  }

  private comes(ask: http.IncomingMessage, tell: http.ServerResponse) {
    const page = /^\/outside\/(answer|saml\/[^/]+\/(?:answer|no))\b/.exec(ask.url ?? "")?.[1];
    passOn(Number(new URL(this.hallkeep.address).port), ask, tell, (said) => {
      if (page === undefined) return;
      this.seen.push({
        asked: `${ask.method} ${page.replace(/saml\/[^/]+\//, "saml/")}`,
        cookies: ask.headers.cookie !== undefined,
        site: `${ask.headers["sec-fetch-site"]}`,
        sets: said.headers["set-cookie"] !== undefined,
      });
    });
  }

  /** A browser that nobody has used, with a device that keeps passkeys. */
  async somebody(): Promise<Page> {
    const context = await this.browser.newContext({
      proxy: { server: this.proxy },
      ignoreHTTPSErrors: true,
    });
    this.contexts.push(context);
    await context.credentials.install();
    const page = await context.newPage();
    listen(page, this.complaints);
    return page;
  }

  /** The organization's owner, who has a key for what the API does. */
  async owner(): Promise<Page> {
    const { hallkeep } = this;
    const owner = await this.somebody();
    await setUpAt(await hallkeep.setupLink(), owner);
    await hallkeep.agentsWaitForNobody();
    this.apiKey = JSON.parse(hallkeep.run("key", "create", "--owner", "--json")).secret;
    const [organization] = await hallkeep.database`SELECT id FROM organizations`;
    this.logins = `/api/v1/organizations/${organization?.id}/outside-logins`;
    return owner;
  }

  /** Lets people come in by the login, which only SQL does yet. */
  async turnOn(login: string) {
    const { database } = this.hallkeep;
    const rules = JSON.stringify({ methods: ["passkey", "outside_login"], second_step: false });
    await database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
    await database`UPDATE outside_logins SET disabled_at = NULL WHERE id = ${login}`;
  }

  /** Whoever is signed in connects their account there. The sign-in page is not for them, so they take its link. */
  async connects(page: Page, login: string) {
    await page.goto(`https://${OURS}/outside/go/${login}`);
    await press(page, "Connect");
    await expect(page).toHaveURL(CONSOLE);
  }

  /** The API of the outside logins, as an admin's program asks it. */
  async api<T = Login>(method: string, path: string, sent?: object): Promise<T> {
    const said = await fetch(`${this.hallkeep.address}${this.logins}${path}`, {
      method,
      headers: { authorization: `Bearer ${this.apiKey}`, "content-type": "application/json" },
      ...(sent && { body: JSON.stringify(sent) }),
    });
    const text = await said.text();
    expect(said.ok, text).toBe(true);
    return JSON.parse(text);
  }

  private async close() {
    try {
      // After a test that took too long the browser is gone already.
      for (const context of this.contexts) await context.close();
    } finally {
      for (const server of this.servers) {
        (server as http.Server).closeAllConnections();
        server.close();
      }
      await this.hallkeep.stop();
    }
  }
}
