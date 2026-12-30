// Coming back from a customer's own server by SAML, over https and between two sites (ticket 45, refusal R68). Its
// page posts the answer, and a browser leaves our cookies out of that: ADR 0010 rests on what the three browsers do
// there, so it is held here and not by reading. What is refused in an answer is in crates/saml, and on these pages in
// crates/hallkeep/src/outside_saml_try.rs and outside_saml_coming.rs.

import type { IncomingMessage, ServerResponse } from "node:http";
import { createHash, createPrivateKey, randomBytes, sign as signs } from "node:crypto";
import { inflateRawSync } from "node:zlib";
import type { Browser, Page } from "@playwright/test";
import { expect, test } from "../hallkeep.ts";
import { Around, CONSOLE, follow, OURS, pair, press } from "./around.ts";

const THEM = "https://sso.northwind.example/metadata";
/** One of another site, as nearly every company's is, and one under our own domain, to which a browser gives more. */
const THEIRS = ["sso.northwind.example", "sso.example.com"];
const STRANGER = "elsewhere.example";

const heading = (page: Page) => page.getByRole("heading", { level: 1 });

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

/** Northwind's server, beside a stranger's page. */
class Northwind {
  readonly key = pair("sso.northwind.example");
  /** Whether it signs what it says. */
  holds = true;

  async walk(browser: Browser, complaints: string[], goes: (around: Around) => Promise<void>) {
    const hosts = [...THEIRS, STRANGER];
    await Around.walk(browser, complaints, { hosts, answer: (...asked) => this.answer(...asked) }, goes);
  }

  private answer(ask: IncomingMessage, tell: ServerResponse) {
    const at = new URL(ask.url ?? "/", `https://${ask.headers.host}`);
    const to = at.searchParams.get("to");
    const request = at.searchParams.get("SAMLRequest");
    tell.setHeader("content-type", "text/html");
    if (at.hostname === STRANGER && to) tell.end(posts(to, "<a/>"));
    else if (request) tell.end(answer(request, this.key.key, this.holds));
    else tell.writeHead(404).end();
  }

  /** The owner, and this server's login, which is set up and off. */
  async setUp(around: Around, host: string) {
    const owner = await around.owner();
    const { id } = await around.api("POST", "", { kind: "saml", title: "Northwind" });
    const saml = { sign_in_address: `https://${host}/sign-in`, certificates: [this.key.cert] };
    const set = await around.api("PATCH", `/${id}`, { issuer: THEM, saml });
    return { owner, id, tried: set.try_address, answers: set.return_address };
  }
}

const cookies = async (page: Page) =>
  (await page.context().cookies(`https://${OURS}`)).map((one) => `${one.name}=${one.value}`).sort();

for (const host of THEIRS) {
  test(`an owner tries it and comes back from ${host}`, async ({ browser, complaints }) => {
    const northwind = new Northwind();
    await northwind.walk(browser, complaints, async (around) => {
      const { owner, tried, answers } = await northwind.setUp(around, host);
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
      northwind.holds = false;
      await goes();
      await expect(owner.getByText("You can mend this")).toBeVisible();

      // A stranger's page posts one of its own while they wait, in the same browser. It says nothing to them.
      await goes();
      await expect(owner.getByText("You can mend this")).toBeVisible();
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
  const northwind = new Northwind();
  await northwind.walk(browser, complaints, async (around) => {
    const { owner, id, tried } = await northwind.setUp(around, "sso.northwind.example");
    // The owner tries it, reads what it believes, and turns it on.
    const rules = JSON.stringify({ methods: ["passkey"], second_step: false });
    await around.hallkeep.database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
    await owner.goto(tried);
    await press(owner, "Go on to Northwind");
    await expect(owner.getByText("Northwind works")).toBeVisible();
    await owner.goto(`${CONSOLE}/settings?open=outside.${id}`);
    await expect(owner.getByText("It signed your try.")).toBeVisible();
    await press(owner, "Turn on Northwind");
    await expect(owner.getByText("On. People sign in with it.")).toBeVisible();

    const fresh = await around.somebody();
    const comes = async (page: Page) => {
      await page.goto(`https://${OURS}/sign-in`);
      await follow(page, "Go on with Northwind");
    };
    await comes(fresh);
    await expect(heading(fresh)).toHaveText(
      "Northwind Dental does not know this Northwind account yet",
    );

    await around.connects(owner, id);

    around.seen.length = 0;
    await comes(fresh);
    await expect(fresh).toHaveURL(CONSOLE);
    expect(around.seen.map((one) => [one.asked, one.cookies, one.sets])).toEqual([
      ["POST saml/answer", false, false],
      ["GET answer", true, true],
    ]);
  });
});
