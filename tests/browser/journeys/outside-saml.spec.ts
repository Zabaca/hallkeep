// Coming back from a customer's own server by SAML, over https and between two sites (ticket 45, refusal R68). Its
// page posts the answer, and a browser leaves our cookies out of that: ADR 0010 rests on what the three browsers do
// there, so it is held here and not by reading. What is refused in an answer is in crates/saml, and on these pages in
// crates/hallkeep/src/outside_saml_try.rs and outside_saml_coming.rs.

import { execFileSync } from "node:child_process";
import { createHash, createPrivateKey, randomBytes, sign as signs } from "node:crypto";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import https from "node:https";
import { type AddressInfo, connect, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";
import type { Browser, BrowserContext, Page } from "@playwright/test";
import { setUpAt } from "../device.ts";
import { expect, Hallkeep, listen, test } from "../hallkeep.ts";

const OURS = "login.example.com";
const THEM = "https://sso.northwind.example/metadata";
/** One of another site, as nearly every company's is, and one under our own domain, to which a browser gives more. */
const THEIRS = ["sso.northwind.example", "sso.example.com"];
const STRANGER = "elsewhere.example";
/** Where an owner is once they are signed in. */
const CONSOLE = `https://${OURS}/console/northwind-dental`;

const press = (page: Page, name: string) => page.getByRole("button", { name }).press("Enter");
const follow = (page: Page, name: string) => page.getByRole("link", { name }).press("Enter");
const heading = (page: Page) => page.getByRole("heading", { level: 1 });

/** A key and its certificate, for as long as this runs. */
function pair(name: string) {
  const folder = mkdtempSync(join(tmpdir(), "hallkeep-journey-"));
  const [key, cert] = [join(folder, "key"), join(folder, "cert")];
  const made = `req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 9 -subj /CN=${name}`;
  execFileSync("openssl", [...made.split(" "), "-keyout", key, "-out", cert], { stdio: "ignore" });
  const read = { key: readFileSync(key, "utf8"), cert: readFileSync(cert, "utf8") };
  rmSync(folder, { recursive: true });
  return read;
}

/** What Northwind's server says of Robin in answer to a request: the page that posts it. */
function answer(request: string, key: string, holds: boolean): string {
  const asked = inflateRawSync(Buffer.from(request, "base64")).toString();
  const found = (what: RegExp) => what.exec(asked)?.[1] ?? "";
  const [id, to, us] = [
    found(/ ID="([^"]*)"/),
    found(/ AssertionConsumerServiceURL="([^"]*)"/),
    found(/Issuer[^>]*>([^<]*)</),
  ];
  const at = (more: number) => `${new Date(Date.now() + more * 1000).toISOString().slice(0, 19)}Z`;
  const [now, until, own] = [at(-1), at(240), `_${randomBytes(16).toString("hex")}`];
  const ds = "http://www.w3.org/2000/09/xmldsig#";
  const c14n = "http://www.w3.org/2001/10/xml-exc-c14n#";
  const saml = "urn:oasis:names:tc:SAML:2.0";
  // Written as exclusive canonicalization has it, so what is signed is this very text.
  const said = `<saml:Assertion xmlns:saml="${saml}:assertion" ID="${own}" IssueInstant="${now}" Version="2.0"><saml:Issuer>${THEM}</saml:Issuer><saml:Subject><saml:NameID Format="${saml}:nameid-format:persistent">Robin-0042</saml:NameID><saml:SubjectConfirmation Method="${saml}:cm:bearer"><saml:SubjectConfirmationData InResponseTo="${id}" NotOnOrAfter="${until}" Recipient="${to}"></saml:SubjectConfirmationData></saml:SubjectConfirmation></saml:Subject><saml:Conditions><saml:AudienceRestriction><saml:Audience>${us}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement AuthnInstant="${now}"><saml:AuthnContext><saml:AuthnContextClassRef>${saml}:ac:classes:Password</saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement></saml:Assertion>`;
  const digest = createHash("sha256").update(said).digest("base64");
  const info = (declares: string) =>
    `<ds:SignedInfo${declares}><ds:CanonicalizationMethod Algorithm="${c14n}"></ds:CanonicalizationMethod><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"></ds:SignatureMethod><ds:Reference URI="#${own}"><ds:Transforms><ds:Transform Algorithm="${ds}enveloped-signature"></ds:Transform><ds:Transform Algorithm="${c14n}"></ds:Transform></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"></ds:DigestMethod><ds:DigestValue>${digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>`;
  const covers = Buffer.from(info(` xmlns:ds="${ds}"`));
  const by = { key: createPrivateKey(key), dsaEncoding: "ieee-p1363" } as const;
  const value = signs("sha256", covers, by).toString("base64");
  const signature = `<ds:Signature xmlns:ds="${ds}">${info("")}<ds:SignatureValue>${value}</ds:SignatureValue></ds:Signature>`;
  const signed = said.replace("</saml:Issuer>", `</saml:Issuer>${signature}`);
  const whole = `<samlp:Response xmlns:samlp="${saml}:protocol" xmlns:saml="${saml}:assertion" Destination="${to}" ID="_r" InResponseTo="${id}" IssueInstant="${now}" Version="2.0"><saml:Issuer>${THEM}</saml:Issuer><samlp:Status><samlp:StatusCode Value="${saml}:status:Success"/></samlp:Status>${holds ? signed : signed.replace("Robin-0042", "Robin-0043")}</samlp:Response>`;
  return posts(to, whole);
}

const posts = (to: string, whole: string) =>
  `<form method="post" action="${to}"><input name="SAMLResponse" value="${Buffer.from(whole).toString("base64")}"></form><script>document.forms[0].submit()</script>`;

/** What the browser sent to the pages of a login, and what it was given to keep. */
type Seen = { asked: string; cookies: boolean; site: string; sets: boolean };

/** Hallkeep behind https, Northwind's server and a stranger's page, which browsers reach by a proxy that knows them all. */
class Around {
  readonly key = pair("sso.northwind.example");
  readonly seen: Seen[] = [];
  /** Whether Northwind's server signs what it says. */
  holds = true;
  private readonly servers: Server[] = [];
  private readonly contexts: BrowserContext[] = [];
  private proxy = "";
  private apiKey = "";

  private constructor(
    readonly hallkeep: Hallkeep,
    private readonly browser: Browser,
    private readonly complaints: string[],
  ) {}

  static async open(browser: Browser, complaints: string[]): Promise<Around> {
    const hallkeep = await Hallkeep.start({ HALLKEEP_PUBLIC_ADDRESS: `https://${OURS}` });
    const around = new Around(hallkeep, browser, complaints);
    try {
      await around.listen();
    } catch (error) {
      await around.close();
      throw error;
    }
    return around;
  }

  private async listen() {
    const web = pair("web");
    const ours = https.createServer(web, (ask, tell) => this.passOn(ask, tell));
    const theirs = https.createServer(web, (ask, tell) => {
      const at = new URL(ask.url ?? "/", `https://${ask.headers.host}`);
      const to = at.searchParams.get("to");
      const request = at.searchParams.get("SAMLRequest");
      tell.setHeader("content-type", "text/html");
      if (at.hostname === STRANGER && to) tell.end(posts(to, "<a/>"));
      else if (request) tell.end(answer(request, this.key.key, this.holds));
      else tell.writeHead(404).end();
    });
    const proxy = http.createServer((_, tell) => tell.writeHead(502).end());
    proxy.on("connect", (ask, from) => {
      const host = (ask.url ?? "").split(":")[0] ?? "";
      const to = host === OURS ? ours : [...THEIRS, STRANGER].includes(host) ? theirs : undefined;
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

  private passOn(ask: http.IncomingMessage, tell: http.ServerResponse) {
    const to = new URL(this.hallkeep.address);
    const { method, headers } = ask;
    const path = ask.url ?? "/";
    const on = http.request({ host: "127.0.0.1", port: to.port, method, path, headers }, (said) => {
      const page = /^\/outside\/(answer|saml\/[^/]+\/(?:answer|no))\b/.exec(path)?.[1];
      if (page !== undefined) {
        this.seen.push({
          asked: `${method} ${page.replace(/saml\/[^/]+\//, "saml/")}`,
          cookies: headers.cookie !== undefined,
          site: `${headers["sec-fetch-site"]}`,
          sets: said.headers["set-cookie"] !== undefined,
        });
      }
      tell.writeHead(said.statusCode ?? 502, said.rawHeaders);
      said.pipe(tell);
    });
    on.on("error", () => tell.destroy());
    ask.pipe(on);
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

  private async api<T>(method: string, path: string, sent: object): Promise<T> {
    const said = await fetch(`${this.hallkeep.address}/api/v1/organizations/${path}`, {
      method,
      headers: { authorization: `Bearer ${this.apiKey}`, "content-type": "application/json" },
      body: JSON.stringify(sent),
    });
    const text = await said.text();
    expect(said.ok, text).toBe(true);
    return JSON.parse(text);
  }

  /** The owner, and Northwind's login, which is set up and off. */
  async setUp(host: string): Promise<{ owner: Page; tried: string; answers: string; id: string }> {
    const { hallkeep } = this;
    const owner = await this.somebody();
    await setUpAt(await hallkeep.setupLink(), owner);
    await hallkeep.agentsWaitForNobody();
    this.apiKey = JSON.parse(hallkeep.run("key", "create", "--owner", "--json")).secret;
    const [organization] = await hallkeep.database`SELECT id FROM organizations`;
    const logins = `${organization?.id}/outside-logins`;
    const title = "Northwind";
    const { id } = await this.api<{ id: string }>("POST", logins, { kind: "saml", title });
    const saml = { sign_in_address: `https://${host}/sign-in`, certificates: [this.key.cert] };
    const set = await this.api<{ try_address: string; return_address: string }>(
      "PATCH",
      `${logins}/${id}`,
      { issuer: THEM, saml },
    );
    return { owner, tried: set.try_address, answers: set.return_address, id };
  }

  async close() {
    for (const context of this.contexts) await context.close();
    for (const server of this.servers) {
      (server as http.Server).closeAllConnections();
      server.close();
    }
    await this.hallkeep.stop();
  }
}

async function walk(
  browser: Browser,
  complaints: string[],
  goes: (around: Around) => Promise<void>,
) {
  const around = await Around.open(browser, complaints);
  try {
    await goes(around);
  } finally {
    await around.close();
  }
}

const cookies = async (page: Page) =>
  (await page.context().cookies(`https://${OURS}`)).map((one) => `${one.name}=${one.value}`).sort();

for (const host of THEIRS) {
  test(`an owner tries it and comes back from ${host}`, async ({ browser, complaints }) => {
    await walk(browser, complaints, async (around) => {
      const { owner, tried, answers } = await around.setUp(host);
      const goes = async () => {
        await owner.goto(tried);
        await press(owner, "Go on to Northwind");
      };
      await owner.goto(tried);
      const before = await cookies(owner);
      await goes();
      await expect(owner.getByText("Northwind works")).toBeVisible();
      await expect(owner.getByText("Robin-0042")).toBeVisible();
      const [posted, came] = around.seen;
      const isOther = host === "sso.northwind.example";
      expect(posted).toMatchObject({ asked: "POST saml/answer", sets: false });
      // Else the step after it would not be needed.
      if (isOther) expect(posted?.cookies).toBe(false);
      expect(came).toMatchObject({ asked: "GET answer", cookies: true, sets: false });

      // One that says something else than was signed: whoever set off is told why.
      around.holds = false;
      await goes();
      await expect(owner.getByText("You can mend this")).toBeVisible();

      // A stranger's page posts one of its own while they wait, in the same browser. It says nothing to them.
      await goes();
      const other = await owner.context().newPage();
      await other.goto(`https://${STRANGER}/?to=${encodeURIComponent(answers)}`);
      await other.waitForURL(/\/no\b/);
      await expect(other.getByText("You can mend this")).toHaveCount(0);
      expect(around.seen.at(-1)).toMatchObject({ asked: "GET saml/no", sets: false });
      expect(await cookies(owner)).toEqual(before);
    });
  });
}

test("whoever connected their account signs in by it at a browser that knows nothing", async ({
  browser,
  complaints,
}) => {
  await walk(browser, complaints, async (around) => {
    const { owner } = await around.setUp("sso.northwind.example");
    const { database } = around.hallkeep;
    const rules = JSON.stringify({ methods: ["passkey", "outside_login"], second_step: false });
    await database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
    // Only SQL turns one on yet.
    await database`UPDATE outside_logins SET disabled_at = NULL`;

    const fresh = await around.somebody();
    const comes = async (page: Page) => {
      await page.goto(`https://${OURS}/sign-in`);
      await follow(page, "Go on with Northwind");
    };
    await comes(fresh);
    await expect(heading(fresh)).toHaveText(
      "Northwind Dental does not know this Northwind account yet",
    );

    // The sign-in page is not for somebody who is signed in, so they take the link that it has.
    const [login] = await database`SELECT id FROM outside_logins`;
    await owner.goto(`https://${OURS}/outside/go/${login?.id}`);
    await press(owner, "Connect");
    await expect(owner).toHaveURL(CONSOLE);

    around.seen.length = 0;
    await comes(fresh);
    await expect(fresh).toHaveURL(CONSOLE);
    expect(around.seen.map((one) => [one.asked, one.cookies, one.sets])).toEqual([
      ["POST saml/answer", false, false],
      ["GET answer", true, true],
    ]);
  });
});
