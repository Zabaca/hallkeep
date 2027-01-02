// Ticket 45, part i: a company's own server by SAML is set up in the console. Our values are copied, theirs are read
// from their metadata before anything is saved, and certificates come and go. An owner turns it on for the list that
// they read (part h). Trying it is in journeys/.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { beside, held, northwind } from "./console.ts";
import { expect, test } from "./hallkeep.ts";
import { pair } from "./journeys/around.ts";

async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1280, height: 800 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1280]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await held(page, name, `${width}-${colorScheme}`, true);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

const bare = (pem: string) => pem.replace(/-----[^-]+-----|\s/g, "");

const THEM = "https://sso.northwind.example/metadata";
const SIGN_IN = "https://sso.northwind.example/sign-in";
const metadata = (certificate: string) =>
  `<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="${THEM}"><md:IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data><ds:X509Certificate>${bare(certificate)}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="${SIGN_IN}"/></md:IDPSSODescriptor></md:EntityDescriptor>`;

test("a company's own server by SAML is set up, its certificates come and go, and it is removed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  const [first, next] = [pair("sso.northwind.example"), pair("sso.northwind.example")];
  const panel = beside(page);

  await page.goto(`${home}/settings?open=outside-logins`);
  await panel.getByText("More", { exact: true }).click();
  await page.getByRole("button", { name: "Your company's own server, by SAML" }).click();
  await expect(panel).toContainText("For Entra ID, Okta, Google Workspace");
  await page.getByRole("button", { name: "Add it, turned off" }).click();
  await expect(panel).toContainText("Give what stands on the button.");
  await page.getByRole("textbox", { name: "What stands on the button" }).fill("Northwind");
  await page.getByRole("button", { name: "Add it, turned off" }).click();

  // Ours first, then theirs.
  await expect(panel).toContainText("Put these into your server");
  await expect(panel).toContainText("Off. Not everything of your server is here yet.");
  await expect(panel.getByRole("list", { name: "For your server", exact: true })).toContainText(
    "/outside/saml/",
  );
  await shown(page, "saml-missing");
  const theirs = page.getByRole("textbox", {
    name: "Its metadata: the link, or the text of the file",
  });
  await theirs.fill(metadata(first.cert));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText(`It calls itself ${THEM}.`);
  await expect(panel).toContainText("is sso.northwind.example your company's?");
  await expect(panel).toContainText("It signs with one certificate, good until");
  const saved = async () => {
    const [login] = await hallkeep.database`SELECT issuer, sign_in FROM outside_logins`;
    return login;
  };
  expect((await saved()).issuer).toBeNull();
  await page.getByRole("button", { name: "Save it" }).click();
  await expect(panel).toContainText("Off. Nobody has tried it since it was last changed.");
  expect(await saved()).toEqual({ issuer: THEM, sign_in: SIGN_IN });
  await expect(page.getByRole("link", { name: "Try it with an account of yours" })).toBeVisible();
  // Nobody turns on what nobody tried.
  await expect(page.getByRole("button", { name: /Turn on/ })).toHaveCount(0);

  const certificates = panel.getByRole("list", {
    name: "Certificates that Hallkeep takes answers by",
  });
  await expect(certificates.getByRole("listitem")).toHaveCount(1);
  await panel.getByText("Add one", { exact: true }).click();
  await page.getByRole("textbox", { name: "The new certificate" }).fill(next.cert);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(certificates.getByRole("listitem")).toHaveCount(2);
  await shown(page, "saml-untried");

  // Why it goes is said first, and nothing is ticked beforehand.
  await certificates
    .getByRole("button", { name: /^Take away / })
    .first()
    .click();
  await page.getByRole("button", { name: "Take it away" }).click();
  await expect(certificates).toContainText("Say why.");
  await page.getByRole("radio", { name: "Our server uses another one now" }).check();
  await expect(certificates).toContainText("Nobody is signed out.");
  await shown(page, "saml-take-away");
  await page.getByRole("button", { name: "Take it away" }).click();
  await expect(certificates.getByRole("listitem")).toHaveCount(1);

  // Somebody adds one meanwhile: the list from before does not take it out unseen.
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const [{ id }] = await hallkeep.database`SELECT id FROM outside_logins`;
  const now = await (await page.request.get(`${at}/${id}`)).json();
  const meanwhile = await page.request.patch(`${at}/${id}`, {
    headers: { origin: hallkeep.address },
    data: {
      saml: { certificates: [now.saml.certificates[0].fingerprint, first.cert] },
    },
  });
  expect(meanwhile.ok(), await meanwhile.text()).toBe(true);
  await page.getByRole("textbox", { name: "The new certificate" }).fill(pair("x.example").cert);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(panel).toContainText("It was changed since you read it");
  // It was read again, and nothing was lost.
  await expect(certificates.getByRole("listitem")).toHaveCount(2);

  await page
    .getByRole("textbox", { name: "The attribute that holds their email address" })
    .fill("mail");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect
    .poll(
      async () => (await hallkeep.database`SELECT address_in FROM outside_logins`)[0]?.address_in,
    )
    .toBe("mail");

  await page.getByRole("button", { name: "Remove Northwind" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("Its settings and its certificates.");
  await page.getByRole("button", { name: "Remove Northwind" }).last().click();
  await expect
    .poll(async () => (await hallkeep.database`SELECT id FROM outside_logins`).length)
    .toBe(0);
});

/** Two certificates of one key, as a server makes one anew. */
function twins() {
  const dir = mkdtempSync(join(tmpdir(), "hallkeep-journey-"));
  const [key, cert] = [join(dir, "key"), join(dir, "cert")];
  const make = (of: string[]) => {
    execFileSync(
      "openssl",
      ["req", "-x509", ...of, "-days", "400", "-subj", "/CN=sso", "-out", cert],
      {
        stdio: "ignore",
      },
    );
    return readFileSync(cert, "utf8");
  };
  const curve = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"];
  const both = [make([...curve, "-keyout", key]), make(["-new", "-key", key])];
  rmSync(dir, { recursive: true });
  return both;
}

test("of two certificates with one key, the other one takes what the server signs", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const made = await page.request.post(at, {
    headers: { origin: hallkeep.address },
    data: { kind: "saml", title: "Northwind", saml: { certificates: twins() } },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const { id } = await made.json();
  await hallkeep.database`UPDATE outside_certificates SET last_signed_at = now()
    WHERE fingerprint = (SELECT min(fingerprint::bytea) FROM outside_certificates)`;
  await page.goto(`${home}/settings?open=outside.${id}`);
  const signed = beside(page).getByRole("listitem").filter({ hasText: "Last signed" });
  await signed.getByRole("button", { name: /^Take away / }).click();
  await page.getByRole("radio", { name: "Our server uses another one now" }).check();
  await expect(signed).toContainText("Nobody is signed out.");
  await expect(signed).not.toContainText("has never signed anything. Nobody may come in");
});

// What is said before a press that costs somebody their sign-in, and after somebody else changed the list.
test("who is signed out or shut out by a change is said before it is made", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  const panel = beside(page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const origin = { origin: hallkeep.address };
  const made = await page.request.post(at, {
    headers: origin,
    data: {
      kind: "saml",
      title: "Northwind",
      issuer: THEM,
      saml: { sign_in_address: SIGN_IN, certificates: [pair("a").cert, pair("b").cert] },
    },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const { id } = await made.json();
  const open = () => page.goto(`${home}/settings?open=outside.${id}`);
  const list = panel.getByRole("list", { name: "Certificates that Hallkeep takes answers by" });
  const take = () => page.getByRole("button", { name: "Take it away" });
  await open();
  await expect(list.getByRole("listitem")).toHaveCount(2);

  // Somebody else takes one meanwhile, and the list from before is pressed on.
  await panel.getByText("Add one", { exact: true }).click();
  await page.getByRole("textbox", { name: "The new certificate" }).fill(pair("c").cert);
  const had = (await (await page.request.get(`${at}/${id}`)).json()).saml.certificates;
  const gone = await page.request.patch(`${at}/${id}`, {
    headers: origin,
    data: { saml: { certificates: [had[1].fingerprint], taken_because: "replaced" } },
  });
  expect(gone.ok(), await gone.text()).toBe(true);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(panel).toContainText("It was changed since you read it");
  await expect(panel).not.toContainText("does not read");
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(list.getByRole("listitem")).toHaveCount(2);

  // On, and only one of the two has signed: what stays when it goes has never signed.
  await hallkeep.database`UPDATE outside_logins SET disabled_at = NULL, tried_at = now()`;
  await hallkeep.database`UPDATE outside_certificates SET last_signed_at = now()
    WHERE fingerprint = (SELECT min(fingerprint::bytea) FROM outside_certificates)`;
  await open();
  const signed = list.getByRole("listitem").filter({ hasText: "Last signed" });
  await signed.getByRole("button", { name: /^Take away / }).click();
  await expect(signed).toContainText("Nobody may come in by this login until your server uses it.");
  // Whoever took a key can still be in an app, and that is said before it is done.
  const stays = "somebody who is in one stays there until it asks again";
  await expect(signed).not.toContainText(stays);
  await signed.getByRole("radio", { name: "Somebody else may have its key" }).check();
  await expect(signed).toContainText(stays);
  await expect(signed).toContainText("end their sessions in the apps themselves");
  await shown(page, "saml-known");
  await signed.getByRole("button", { name: "Keep it" }).click();

  // Another address while it is on: said before the press, and the page then has the try.
  await expect(panel).not.toContainText("signed out when you save");
  await page
    .getByRole("textbox", { name: "Where people sign in" })
    .fill("https://other.example/in");
  await expect(panel).toContainText("is signed out when you save this address");
  await expect(panel).toContainText(stays);
  await shown(page, "saml-moves");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(panel).toContainText("nobody has tried it as it is now");
  await expect(page.getByRole("link", { name: "Try it with an account of yours" })).toBeVisible();

  // Off, somebody connected, one certificate, and whoever reads is an admin.
  await hallkeep.database`UPDATE outside_logins SET disabled_at = now()`;
  const [left] = (await (await page.request.get(`${at}/${id}`)).json()).saml.certificates;
  const one = await page.request.patch(`${at}/${id}`, {
    headers: origin,
    data: { saml: { certificates: [left.fingerprint], taken_because: "replaced" } },
  });
  expect(one.ok(), await one.text()).toBe(true);
  await hallkeep.database`
    INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at, by_saml)
    SELECT gen_random_uuid(), organization_id, person_id, ${id}, ${THEM}, 'ana', now(), true
    FROM memberships WHERE name = 'Ana Duarte'`;
  await hallkeep.database`
    INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m, roles r
    WHERE m.name = 'Ana Duarte' AND r.key = 'owner' AND r.organization_id = m.organization_id`;
  await hallkeep.database`
    UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = 'admin'
      AND organization_id = membership_roles.organization_id)
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;
  await open();
  await expect(panel).toContainText("only an owner adds a certificate");
  await list.getByRole("button", { name: /^Take away / }).click();
  await expect(list).toContainText("so only an owner can put one back");
  await shown(page, "saml-only-one");
  await page.getByRole("radio", { name: "Our server uses another one now" }).check();
  await take().click();
  await expect(list.getByRole("listitem")).toHaveCount(0);
});

// Refusal R69: whoever turns it on tried it themselves, reads who set what, and says what stays. Nothing is ticked for
// them.
test("an owner turns it on for the list that they read", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  const panel = beside(page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const made = await page.request.post(at, {
    headers: { origin: hallkeep.address },
    data: {
      kind: "saml",
      title: "Northwind",
      issuer: THEM,
      saml: { sign_in_address: SIGN_IN, certificates: [pair("a").cert, pair("b").cert] },
    },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const { id, saml } = await made.json();
  const [theirs, other] = saml.certificates.map((one: { fingerprint: string }) => one.fingerprint);
  const { database } = hallkeep;
  const rules = JSON.stringify({ methods: ["passkey"], second_step: false });
  await database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
  const tries = async (name: string) => {
    await database`UPDATE outside_logins SET tried_at = now(), tried_name_is_address = true,
      tried_with = decode(${theirs.replaceAll(":", "")}, 'hex'),
      tried_by = (SELECT id FROM memberships WHERE name = ${name})`;
  };
  // Ana put the other one there.
  await database.begin(async (all) => {
    // Who added one is written once, so the walls that hold that stand aside.
    await all`SET LOCAL session_replication_role = replica`;
    await all`UPDATE outside_certificates
      SET added_by_membership = (SELECT id FROM memberships WHERE name = 'Ana Duarte')
      WHERE fingerprint::bytea = decode(${other.replaceAll(":", "")}, 'hex')`;
  });
  const open = () => page.goto(`${home}/settings?open=outside.${id}`);
  const turnOn = page.getByRole("button", { name: "Turn on Northwind" });

  await tries("Ana Duarte");
  await open();
  await expect(panel).toContainText("New, not audited.");
  await expect(panel).toContainText("Ana Duarte made the last try");
  await expect(turnOn).toHaveCount(0);
  await shown(page, "saml-tried-by-another");

  await tries("Robin Vega");
  // Ana is here no more, so what they had a key for is to be looked at.
  await database`UPDATE memberships SET ended_at = now() WHERE name = 'Ana Duarte'`;
  await open();
  await expect(panel).toContainText(/by Ana Duarte \(.+@.+\), who left on /);
  await expect(panel.getByText("Whoever left may still have its key")).toHaveCount(1);
  await shown(page, "saml-ready-left");
  await database.begin(async (all) => {
    await all`SET LOCAL session_replication_role = replica`;
    await all`UPDATE memberships SET ended_at = NULL WHERE name = 'Ana Duarte'`;
  });
  await open();
  const list = panel.getByRole("list", { name: "What it takes answers by" });
  const [doubted, signed, address] = [0, 1, 2].map((n) => list.getByRole("listitem").nth(n));
  await expect(doubted).toContainText(other);
  await expect(doubted).toContainText("nothing shows that it is your server's");
  await expect(doubted).toContainText(/by Ana Duarte \(.+@.+\)/);
  await expect(signed).toContainText(theirs);
  await expect(signed).toContainText("It signed your try.");
  await expect(signed).toContainText("by you.");
  await expect(address).toContainText(SIGN_IN);
  await expect(address).toContainText("by you.");
  const [stays, addresses] = [
    page.getByRole("checkbox", { name: "I know this certificate, and it stays" }),
    page.getByRole("checkbox", { name: /tells people apart by their email address/ }),
  ];
  await expect(stays).not.toBeChecked();
  await expect(addresses).not.toBeChecked();
  await shown(page, "saml-ready");
  await turnOn.click();
  await expect(panel).toContainText("Say of each certificate that did not sign that it stays");
  await stays.check();
  await turnOn.click();
  await expect(panel).toContainText("Say what you do about email addresses");
  await addresses.check();

  // Somebody changes the list meanwhile. It is read again, and what was ticked for the one before is ticked no more.
  const add = await page.request.patch(`${at}/${id}`, {
    headers: { origin: hallkeep.address },
    data: { saml: { certificates: [theirs, other, pair("c").cert] } },
  });
  expect(add.ok(), await add.text()).toBe(true);
  await tries("Robin Vega");
  await turnOn.click();
  await expect(list.getByRole("listitem")).toHaveCount(4);
  const isOn = async () => {
    const [login] = await database`SELECT disabled_at IS NULL AS is_on FROM outside_logins`;
    return login?.is_on;
  };
  expect(await isOn()).toBe(false);
  await expect(stays).toHaveCount(2);
  for (const one of await stays.all()) {
    await expect(one).not.toBeChecked();
    await one.check();
  }
  await expect(addresses).not.toBeChecked();
  await addresses.check();
  await turnOn.click();
  await expect.poll(isOn).toBe(true);
  await expect(panel).toContainText("On. People sign in with it.");
  await expect(turnOn).toHaveCount(0);
});

// Row 799: whoever has the key comes in as anybody who is connected, so a key that is pasted goes nowhere.
test("a private key that is pasted never leaves the page", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const { key, cert } = pair("sso.northwind.example");
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const headers = { origin: hallkeep.address };
  const made = await page.request.post(at, { headers, data: { kind: "saml", title: "Northwind" } });
  expect(made.ok(), await made.text()).toBe(true);
  const { id } = await made.json();
  const sent: string[] = [];
  page.on("request", (one) => sent.push(`${one.url()} ${one.postData() ?? ""}`));
  page.on("console", (one) => sent.push(one.text()));
  // The last line of a key is its public half, and about once in 256 it reads the same in the certificate, which is sent.
  const secret = (line: string) => line.length > 20 && !line.startsWith("-") && !bare(cert).includes(line);
  const inIt = key.split("\n").filter(secret);
  expect(inIt.length).toBeGreaterThanOrEqual(2);
  const nowhere = async () => {
    const kept = await page.evaluate(() =>
      JSON.stringify([{ ...sessionStorage }, { ...localStorage }, location.href]),
    );
    const fields = await page.locator("input, textarea").evaluateAll((all) =>
      all.map((one) => (one as HTMLInputElement).value),
    );
    const all = [...sent, kept, ...fields, await page.content()].join("\n");
    for (const line of inIt) expect(all).not.toContain(line);
    expect(all).not.toMatch(/PRIVATE( |%20)KEY/);
  };
  const panel = beside(page);
  const forms = [key, `${cert}${key}`, bare(key), `${bare(cert)}\n${bare(key)}`];

  await page.goto(`${home}/settings?open=new-outside.saml`);
  for (const form of forms) {
    await page.getByRole("textbox", { name: "What stands on the button" }).fill(form);
    await expect(panel).toContainText("This is a private key.");
    await nowhere();
  }

  await page.goto(`${home}/settings?open=outside.${id}`);
  const theirs = page.getByRole("textbox", { name: "Its metadata: the link" });
  for (const form of [...forms, metadata(key), `${metadata(cert)}\n${bare(key)}`]) {
    await theirs.fill(form);
    await page.getByRole("button", { name: "Read it" }).click();
    await expect(panel).toContainText("Hallkeep has not sent it anywhere");
    await nowhere();
  }
  await shown(page, "saml-key-pasted");
  await panel.getByText("No metadata? Type these three.").click();
  await page.getByRole("textbox", { name: "Where people sign in" }).fill(SIGN_IN);
  const named = page.getByRole("textbox", { name: "What it calls itself" });
  const save = page.getByRole("button", { name: "Save it" });
  for (const form of forms) {
    await named.fill(THEM);
    await page.getByRole("textbox", { name: "Its certificate" }).fill(form);
    await save.click();
    await expect(panel).toContainText("Hallkeep has not sent it anywhere");
    await nowhere();
    await named.fill(form);
    await save.click();
    await expect(panel).toContainText("This is a private key.");
    await nowhere();
  }
  await named.fill(THEM);
  await page.getByRole("textbox", { name: "Its certificate" }).fill(cert);
  await save.click();
  await expect(panel).toContainText("Off. Nobody has tried it since it was last changed.");

  await panel.getByText("Add one", { exact: true }).click();
  for (const form of forms) {
    await page.getByRole("textbox", { name: "The new certificate" }).fill(form);
    await page.getByRole("button", { name: "Add it" }).click();
    await expect(panel).toContainText("Hallkeep has not sent it anywhere");
    await nowhere();
  }
  // What is typed in these is kept in the browser until it is saved.
  for (const name of ["What it is called", "Where people sign in", "The attribute that holds their name"]) {
    await page.getByRole("textbox", { name }).fill(key);
    await expect(panel).toContainText("This is a private key.");
    await nowhere();
  }
  const [{ count }] = await hallkeep.database`SELECT count(*)::int AS count FROM outside_certificates`;
  expect(count).toBe(1);
});

// Rows 796 to 798: what is said of the one that goes and of those that stay, with the days, and after somebody else.
test("a certificate goes with the days of both said, and nobody is talked out of one that leaked", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const headers = { origin: hallkeep.address };
  const saml = { sign_in_address: SIGN_IN, certificates: [pair("a").cert, pair("b").cert] };
  const made = await page.request.post(at, {
    headers,
    data: { kind: "saml", title: "Northwind", issuer: THEM, saml },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const { id, saml: server } = await made.json();
  const [old, used] = server.certificates.map((one: { fingerprint: string }) => one.fingerprint);
  const { database } = hallkeep;
  const signed = (fingerprint: string, days: number) => database`UPDATE outside_certificates
    SET last_signed_at = now() - make_interval(days => ${days})
    WHERE fingerprint::bytea = decode(${fingerprint.replaceAll(":", "")}, 'hex')`;
  await database`UPDATE outside_logins SET disabled_at = NULL, tried_at = now()`;
  await signed(old, 200);
  await signed(used, 0);
  const panel = beside(page);
  const list = panel.getByRole("list", { name: "Certificates that Hallkeep takes answers by" });
  const row = list.getByRole("listitem").filter({ hasText: used });
  const take = row.getByRole("button", { name: `Take away ${used}` });
  await page.goto(`${home}/settings?open=outside.${id}`);
  await take.press("Enter");
  // The question stands where the button was, and so does the focus, and the button has it back.
  await expect(row.locator("[tabindex='-1']")).toBeFocused();
  await row.getByRole("button", { name: "Keep it" }).press("Enter");
  await expect(take).toBeFocused();
  await take.press("Enter");
  await row.getByRole("radio", { name: "Our server uses another one now" }).check();
  await expect(row).toContainText(/This one last signed today at .*, and what stays last signed on /);
  await shown(page, "saml-take-used");
  await row.getByRole("radio", { name: "Somebody else may have its key" }).check();
  await expect(row).toContainText("Take it away all the same. This one last signed today at ");
  await expect(row).toContainText("no login here ever takes one with it anew");
  await shown(page, "saml-take-leaked");

  // Somebody else takes it away first: it is said, and not only gone.
  const { version } = await (await page.request.get(`${at}/${id}`)).json();
  const gone = await page.request.patch(`${at}/${id}`, {
    headers: { ...headers, "if-match": `"${version}"` },
    data: { saml: { certificates: [old], taken_because: "replaced" } },
  });
  expect(gone.ok(), await gone.text()).toBe(true);
  await row.getByRole("button", { name: "Take it away" }).click();
  await expect(panel).toContainText(`Somebody else took ${used} away meanwhile.`);
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(panel).toContainText("If somebody else may have its key, do that now.");
  await shown(page, "saml-gone-meanwhile");
});

// Row 798: two people save what they read of two servers, and the second one's certificates never go under the first.
test("what somebody else saved first is named, and nothing is saved over it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const headers = { origin: hallkeep.address };
  const made = await page.request.post(at, { headers, data: { kind: "saml", title: "Northwind" } });
  const { id } = await made.json();
  await page.goto(`${home}/settings?open=outside.${id}`);
  const panel = beside(page);
  const fill = page.getByRole("textbox", { name: "Its metadata: the link" });
  await fill.fill(metadata(pair("a").cert));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText(`It calls itself ${THEM}.`);
  // Its server still names one whose key others may have. The one beside it is taken without that. Another login that
  // has the same one goes on as it was, and the page names it.
  const known = pair("sso.northwind.example").cert;
  const login = await page.request.patch(`${at}/${id}`, {
    headers,
    data: { saml: { certificates: [known] } },
  });
  expect(login.ok(), await login.text()).toBe(true);
  const dentists = await page.request.post(at, {
    headers,
    data: {
      kind: "saml",
      title: "Dentists",
      issuer: "https://dentists.example",
      saml: { certificates: [known] },
    },
  });
  expect(dentists.ok(), await dentists.text()).toBe(true);
  const saml = { certificates: [known] };
  const labs = await page.request.post(at, {
    headers,
    data: { kind: "saml", title: "Labs", issuer: "https://labs.example", saml },
  });
  expect(labs.ok(), await labs.text()).toBe(true);
  await page.reload();
  await panel.getByRole("button", { name: /^Take away / }).click();
  await page.getByRole("radio", { name: "Somebody else may have its key" }).check();
  await expect(panel).toContainText("Another login that has one already keeps it");
  await page.getByRole("button", { name: "Take it away" }).click();
  await expect(panel).toContainText(
    "still at Dentists and Labs, where nobody comes in while it is off.",
  );
  await expect(panel.getByText("still at Dentists")).toBeInViewport();
  await shown(page, "saml-known-elsewhere");
  // Its name leads there in a tab of its own, so that what is said here stays.
  const opened = page.waitForEvent("popup");
  await panel.getByRole("link", { name: "Labs" }).click();
  const inItsOwn = beside(await opened);
  await expect(inItsOwn.getByRole("heading", { name: "Labs" })).toBeVisible();
  await expect(inItsOwn).not.toContainText("still at");
  // There the certificate is marked, for as long as it is there.
  await expect(inItsOwn).toContainText("Somebody said here that others may have its key");
  await expect(panel).toContainText("Each opens in a tab of its own.");
  await expect(panel).toContainText("still at Dentists and Labs, where");
  // Whoever takes it away there and comes back is not sent there once more.
  await inItsOwn.getByRole("button", { name: /^Take away / }).click();
  await inItsOwn.getByRole("radio", { name: "Somebody else may have its key" }).check();
  await inItsOwn.getByRole("button", { name: "Take it away" }).click();
  await expect(inItsOwn).toContainText("is gone, and no login here takes one with it");
  await (await opened).close();
  // What was read a moment ago is not read again only because somebody looks.
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(panel).toContainText("still at Dentists, where", { timeout: 500 });
  }).toPass({ timeout: 20_000 });
  await page.goto(`${home}/settings?open=outside.${(await dentists.json()).id}`);
  await expect(panel.getByRole("heading", { name: "Dentists" })).toBeVisible();
  await expect(panel).not.toContainText("still at");
  // Its metadata names that one and a new one, and not another that is here. Nothing goes by that, with somebody
  // connected to it too: whoever wants one gone says so at the certificate, with the reason.
  const { id: theirs } = await dentists.json();
  const old = pair("old").cert;
  const both = await page.request.patch(`${at}/${theirs}`, {
    headers,
    data: { saml: { certificates: [known, old] } },
  });
  expect(both.ok(), await both.text()).toBe(true);
  await hallkeep.database`INSERT INTO outside_people
      (id, organization_id, person_id, login_id, issuer, subject, connected_at, by_saml)
    SELECT gen_random_uuid(), l.organization_id, m.person_id, l.id, l.issuer, 'a', now(), true
    FROM outside_logins l JOIN memberships m USING (organization_id) WHERE l.id = ${theirs}::uuid LIMIT 1`;
  await page.reload();
  const named = metadata(pair("new").cert).replace(THEM, "https://dentists.example");
  const where = /<md:KeyDescriptor.*<\/md:KeyDescriptor>/;
  await fill.fill(named.replace(where, (good) => `${where.exec(metadata(known))?.[0]}${good}`));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText("Still there: ");
  await expect(panel).toContainText("this login goes on believing it");
  await expect(panel).toContainText("These stay too, though they are not in there: ");
  await expect(panel).not.toContainText("Left out: ");
  await shown(page, "saml-still-there");
  await page.getByRole("button", { name: "Save it" }).first().click();
  await expect(panel.getByRole("heading", { name: "Try it" })).toBeVisible();
  await expect(panel.getByRole("button", { name: /^Take away / })).toHaveCount(3);
  // One is marked, and whoever is about to take another one away for that reason reads which.
  const list = panel.getByRole("list", { name: "Certificates that Hallkeep takes answers by" });
  await expect(list.getByText("Somebody said here that others may have its key")).toHaveCount(1);
  const unmarked = list.getByRole("listitem").filter({ hasNotText: "Somebody said here" }).first();
  await unmarked.getByRole("button", { name: /^Take away / }).click();
  await expect(panel).not.toContainText("Nobody said so of this one.");
  await page.getByRole("radio", { name: "Somebody else may have its key" }).check();
  await panel.getByText("Nobody said so of this one.").scrollIntoViewIfNeeded();
  await shown(page, "saml-not-the-marked-one");
  await page.getByRole("button", { name: "Keep it" }).click();
  await page.goto(`${home}/settings?open=outside.${id}`);
  await page.reload();
  await fill.fill(metadata(known));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText("No other certificate is in there.");
  await expect(page.getByRole("button", { name: "Save it" }).first()).not.toBeVisible();
  const one = metadata(pair("a").cert);
  const key = /<md:KeyDescriptor.*<\/md:KeyDescriptor>/;
  await fill.fill(one.replace(key, (good) => `${key.exec(metadata(known))?.[0]}${good}`));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText("Left out: ");
  await expect(panel).toContainText("see that it signs with the other one");
  await expect(panel).toContainText("It signs with one certificate, good until");
  await shown(page, "saml-left-out");

  // A server has one login by SAML, so a second one is not offered to be saved.
  const there = await page.request.post(at, {
    headers,
    data: { kind: "saml", title: "Their first", issuer: THEM },
  });
  expect(there.ok(), await there.text()).toBe(true);
  await page.reload();
  await fill.fill(metadata(pair("a").cert));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText('The login "Their first" leads to this server already');
  await expect(page.getByRole("button", { name: "Save it" }).first()).not.toBeVisible();
  const removed = await page.request.delete(`${at}/${(await there.json()).id}`, { headers });
  expect(removed.ok(), await removed.text()).toBe(true);
  await page.reload();
  await fill.fill(metadata(pair("a").cert));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(page.getByRole("button", { name: "Save it" }).first()).toBeVisible();

  const another = "https://other.example/metadata";
  const first = await page.request.patch(`${at}/${id}`, {
    headers,
    data: {
      issuer: another,
      saml: { sign_in_address: "https://other.example/in", certificates: [pair("b").cert] },
    },
  });
  expect(first.ok(), await first.text()).toBe(true);
  await page.getByRole("button", { name: "Save it" }).click();
  await expect(panel).toContainText("Somebody else saved a server here meanwhile");
  await expect(panel).toContainText(`now calls itself ${another}`);
  await expect(panel).toBeFocused();
  await shown(page, "saml-saved-meanwhile");
  const [{ count }] = await hallkeep.database`SELECT count(*)::int AS count FROM outside_certificates
    WHERE login_id = ${id}::uuid`;
  expect(count).toBe(1);
});
