// The certificate that apps with SAML trust: going over to a new one app by app, or at once when somebody may
// have the key, and what Settings and Home say of it.

import { X509Certificate } from "node:crypto";
import type { Page } from "@playwright/test";
import { ask, beside, held, northwind, takesPress, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";
import { SamlApp } from "./saml-app.ts";

// Long walks, each with sign-ins to a real app between the steps.
test.setTimeout(90_000);

interface Login {
  keys: { id: string; state: string; certificate: { pem: string; fingerprint: string } }[];
  apps_staying: { name: string }[];
}
const login = (page: Page, hallkeep: Hallkeep) => ask<Login>(page, hallkeep, "GET", "/saml");
/** As it stands in an answer. */
const inside = (pem: string) => pem.replace(/-----[^-]+-----|\s/g, "");
const make = (page: Page) => page.getByRole("button", { name: "Make a new certificate" });
const apps = (page: Page) => page.getByRole("list", { name: "Apps that use SAML" });
const row = (page: Page, app: string) => apps(page).getByRole("listitem").filter({ hasText: app }).first();
const unfold = (page: Page, what: string) =>
  page.locator("summary", { hasText: what }).press("Enter");

/** Wiki, to which Robin can sign in, and Notes, which nobody can use. */
async function two(hallkeep: Hallkeep, page: Page) {
  const { home } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "DELETE", "/apps/wiki");
  const wiki = await SamlApp.add(hallkeep);
  hallkeep.run("vouch", "robin@example.com", "--yes");
  hallkeep.run("access", "grant", "--app", "wiki", "--person", "robin@example.com");
  const id = "https://notes.example.com";
  const saml = { id, addresses: [{ address: `${id}/acs` }] };
  await ask(page, hallkeep, "POST", "/apps", { name: "notes", title: "Notes", saml });
  /** Robin opens Wiki, and this is the certificate that comes with the answer. */
  const comes = async () => {
    const before = wiki.answers;
    await page.goto(wiki.address);
    await expect.poll(() => wiki.answers).toBe(before + 1);
    return wiki.last;
  };
  const certificate = `${home}/settings?open=setting.certificate`;
  return { home, wiki, comes, certificate };
}

test("each app goes over to a new certificate by itself, and back", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, wiki, comes, certificate } = await two(hallkeep, page);
  const [first] = (await login(page, hallkeep)).keys;
  const old = first?.certificate ?? { pem: "", fingerprint: "" };
  expect(await comes()).toContain(inside(old.pem));

  await page.goto(`${home}/settings`);
  await page.getByRole("button", { name: /The certificate that apps trust\s*Good until/ }).click();
  await expect(title(page)).toHaveText("The certificate that apps trust");
  await expect(beside(page)).toContainText("2 apps are answered with it.");
  await expect(apps(page)).toHaveText(/Notes\s*App\s*Wiki/);
  await expect(beside(page)).toContainText(old.fingerprint);

  await make(page).click();
  await expect(page.getByText("Each app still uses the old one")).toBeVisible();
  await expect(page.locator(":focus")).toContainText("The new certificate is made.");
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await expect(row(page, "Notes")).toContainText("The old one. Nobody of Northwind Dental can use it");
  await expect(page.getByRole("button", { name: /The certificate that apps trust/ })).toContainText(
    "2 apps still use the old one",
  );
  const next = (await login(page, hallkeep)).keys.find((key) => key.state === "active");
  const now = next?.certificate ?? { pem: "", fingerprint: "" };
  expect(now.pem).not.toBe(old.pem);
  // Nothing is changed for Wiki by that.
  await page.goto(`${home}/apps?open=app.wiki`);
  await expect(beside(page)).toContainText("was the last of Northwind Dental who was sent to Wiki");
  expect(await comes()).toContain(inside(old.pem));

  await page.goto(certificate);
  await unfold(page, "Change Wiki");
  await expect(row(page, "Wiki")).toContainText(now.fingerprint);
  await page.getByRole("button", { name: "Wiki has it: use the new one" }).click();
  await expect(page.getByText("Wiki is answered with the new certificate now.")).toBeVisible();
  await expect(page.getByRole("link", { name: "Open Wiki" })).toBeVisible();
  await expect(row(page, "Wiki")).toContainText("The new one, since today at");
  // An app that takes a single one has lost the old one by now, and needs it to go back.
  await unfold(page, "If Wiki has only the new one, first put the old one into it again");
  await expect(row(page, "Wiki").getByText(old.fingerprint)).toBeVisible();
  await expect(beside(page)).toContainText("1 of 2 apps uses the new certificate");
  // Its own page tells that nobody has tried it yet, and only until somebody has.
  await page.goto(`${home}/apps?open=app.wiki`);
  const untried = "Nobody of Northwind Dental has been sent to Wiki since its certificate was changed here, today at";
  await expect(beside(page)).toContainText(untried);
  expect((await login(page, hallkeep)).apps_staying.map((app) => app.name)).toEqual(["notes"]);
  expect(await comes()).toContain(inside(now.pem));
  await page.goto(`${home}/apps?open=app.wiki`);
  await expect(beside(page)).toContainText("was the last of Northwind Dental who was sent to Wiki");

  await page.goto(certificate);
  await page.getByRole("button", { name: "Put Wiki back to the old one" }).click();
  await expect(page.getByText("Wiki is answered with the old certificate again.")).toBeVisible();
  expect(await comes()).toContain(inside(old.pem));
  wiki.stop();
});

test("the old one is ended once each app went over", async ({ hallkeep, device: _, page }) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  await ask(page, hallkeep, "POST", "/saml/keys");
  const [, next] = (await login(page, hallkeep)).keys;
  await went(page, hallkeep, next?.id, { apps_stay: true });
  const now = next?.certificate ?? { pem: "", fingerprint: "" };
  await page.goto(certificate);
  for (const app of ["Wiki", "Notes"]) {
    await expect(page.getByRole("button", { name: "End the old certificate" })).toHaveCount(0);
    await unfold(page, `Change ${app}`);
    await page.getByRole("button", { name: `${app} has it: use the new one` }).click();
    await expect(page.getByText(`${app} is answered with the new certificate now.`)).toBeVisible();
  }
  await expect(beside(page)).toContainText("All 2 apps are answered with the new certificate");
  await page.getByRole("button", { name: "End the old certificate" }).click();
  await page.getByRole("button", { name: "Yes, end the old one" }).click();
  await expect(page.getByText("The old certificate is ended.")).toBeVisible();
  await expect(beside(page)).toContainText(now.fingerprint);
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([next?.id]);
  expect(await comes()).toContain(inside(now.pem));
  wiki.stop();
});

test("when somebody may have the key, all go over at once, after a tick that says what it costs", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, wiki, comes, certificate } = await two(hallkeep, page);
  expect(await comes()).not.toBe("");
  const [stolen] = (await login(page, hallkeep)).keys;
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await expect(beside(page)).toContainText("they can sign in to these apps as anybody");
  const yes = page.getByRole("button", { name: "Yes, change all 2 now and end the old key" });
  await yes.click();
  await expect(page.getByRole("alert")).toContainText("Tick this first.");
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([stolen?.id]);

  await page.getByRole("checkbox", { name: /nobody gets in to these 2 until each has/ }).check();
  await yes.click();
  await expect(page.getByText(/ out of every app that may still have it: Notes, Wiki\./)).toBeVisible();
  const { keys } = await login(page, hallkeep);
  expect(keys.length).toBe(1);
  expect(keys[0]?.id).not.toBe(stolen?.id);
  await expect(beside(page)).toContainText(keys[0]?.certificate.fingerprint ?? "none");
  await page.goto(`${home}/apps?open=app.wiki`);
  await expect(beside(page)).toContainText("since its certificate was changed here, today at");
  const said = await comes();
  expect(said).toContain(inside(keys[0]?.certificate.pem ?? "none"));
  expect(said).not.toContain(inside(stolen?.certificate.pem ?? ""));

  // Begun app by app, and only then does somebody hear of it: what is left goes over, and the old one ends.
  await page.goto(certificate);
  await make(page).click();
  await unfold(page, "Change Wiki");
  await page.getByRole("button", { name: "Wiki has it: use the new one" }).click();
  await expect(page.getByText("Wiki is answered with the new certificate now.")).toBeVisible();
  await unfold(page, "Somebody else may have its key");
  await expect(beside(page)).toContainText("This is about the old one.");
  await page.getByRole("checkbox", { name: /nobody gets in to Notes until it has/ }).check();
  await page.getByRole("button", { name: "Yes, change Notes now and end the old key" }).click();
  // Wiki went over before, and trusts the old one still.
  await expect(page.getByText(/ out of every app that may still have it: Notes, Wiki\./)).toBeVisible();
  await expect(page.getByText("into each app that does not have it, Notes among them: before that nobody gets in there.")).toBeVisible();
  expect((await login(page, hallkeep)).keys.length).toBe(1);
  wiki.stop();
});

test("a theft that stops halfway says so, and ends as one that does not stop", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const told = page.getByText(
    /Take the certificate with the fingerprint \S+ out of every app that may still have it: Notes, Wiki\. .* which stands below, into each of them: before that/,
  );
  // The end fails, and then it is the answer to the signing that is lost.
  const stops = [
    { at: "**/saml/keys/*", method: "DELETE", isDone: false },
    { at: "**/saml/keys/*/sign", method: "POST", isDone: true },
  ];
  for (const { at, method, isDone } of stops) {
    const [stolen] = (await login(page, hallkeep)).keys;
    await page.goto(certificate);
    await unfold(page, "Somebody else may have its key");
    await page.getByRole("checkbox", { name: /nobody gets in to these 2/ }).check();
    await page.route(at, async (route) => {
      if (route.request().method() !== method) return route.fallback();
      if (isDone) await route.fetch();
      await route.abort();
    });
    await page.getByRole("button", { name: "Yes, change all 2 now and end the old key" }).click();
    await expect(page.getByText("The old key is not ended yet.")).toBeVisible();
    await expect(page.getByRole("alert")).toBeVisible();
    await expect(told).toHaveCount(0);
    expect((await login(page, hallkeep)).keys.map((key) => key.id)).toContain(stolen?.id);
    await page.unroute(at);
    // The tick holds: what went wrong changed nothing of what it was given for.
    await page.getByRole("button", { name: /^Yes, .*end the old key/ }).click();
    await expect(told).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
    const { keys } = await login(page, hallkeep);
    expect(keys.length).toBe(1);
    expect(keys[0]?.id).not.toBe(stolen?.id);
  }
  wiki.stop();
});

test("with more than 200 other apps, each with SAML is there and counted", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const db = hallkeep.database;
  await db`SET session_replication_role = replica`;
  const oidc = { redirect_addresses: ["https://chat.example.com/cb"] };
  await ask(page, hallkeep, "POST", "/apps", { name: "chat", title: "Chat", oidc });
  // They are listed by their ids, and these come first.
  await db`INSERT INTO apps SELECT (jsonb_populate_record(a, jsonb_build_object(
      'id', '00000000-0000-4000-8000-' || lpad(n::text, 12, '0'), 'name', 'a' || n))).*
    FROM apps a, generate_series(1, 410) n WHERE a.name = 'chat'`;
  await db`INSERT INTO oidc_connections SELECT (jsonb_populate_record(c, jsonb_build_object(
      'app_id', b.id, 'client_id', c.client_id || b.name))).*
    FROM oidc_connections c JOIN apps a ON a.id = c.app_id, apps b
    WHERE a.name = 'chat' AND b.name ~ '^a[0-9]+$'`;
  const first = await ask<{ items: { name: string }[]; next: string | null }>(
    page,
    hallkeep,
    "GET",
    "/apps?limit=200",
  );
  expect(first.next).not.toBeNull();
  expect(first.items.map((app) => app.name)).not.toContain("wiki");
  await page.goto(certificate);
  await expect(apps(page)).toHaveText(/^\s*App\s*Notes\s*App\s*Wiki\s*$/);
  await unfold(page, "Somebody else may have its key");
  await expect(page.getByRole("checkbox", { name: /nobody gets in to these 2/ })).toBeVisible();
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await expect(apps(page).getByRole("listitem").filter({ hasText: "The old one" })).toHaveCount(2);
  wiki.stop();
});

test("what is refused since somebody else was quicker stays on the page", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  const { keys } = await login(page, hallkeep);
  const [now, old] = ["active", "former"].map((state) => keys.find((key) => key.state === state)?.id);
  const sign = (id: string | undefined, how: object) =>
    ask(page, hallkeep, "POST", `/saml/keys/${id}/sign`, how);
  const refused = async (title: string) => {
    await expect(page.getByRole("alert")).toContainText(title);
    await expect(page.locator(":focus")).toContainText(title);
  };
  await sign(now, {});
  await page.goto(certificate);
  await page.getByRole("button", { name: "End the old certificate" }).click();
  await sign(old, { app: "wiki" });
  await page.getByRole("button", { name: "Yes, end the old one" }).click();
  await refused("The apps have changed since you read this");
  await expect(beside(page)).toContainText("1 of 2 apps uses the new certificate");

  await sign(now, {});
  await page.goto(certificate);
  await expect(page.getByRole("button", { name: "Put Wiki back to the old one" })).toBeVisible();
  await ask(page, hallkeep, "DELETE", `/saml/keys/${old}`);
  await page.getByRole("button", { name: "Put Wiki back to the old one" }).click();
  await refused("There is no such key for SAML here");
  await expect(make(page)).toBeVisible();
  wiki.stop();
});

test("the stolen certificate is named also when only the answer to its end was lost", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const [stolen] = (await login(page, hallkeep)).keys;
  const print = stolen?.certificate.fingerprint ?? "none";
  const said = beside(page).getByRole("status").first();
  await page.goto(certificate);
  const all = async () => {
    await unfold(page, "Somebody else may have its key");
    await page.getByRole("checkbox", { name: /nobody gets in to these 2/ }).check();
    await page.getByRole("button", { name: "Yes, change all 2 now and end the old key" }).click();
  };
  await page.route("**/saml/keys/*", async (route) => {
    if (route.request().method() !== "DELETE") return route.fallback();
    await route.fetch();
    await route.abort();
  });
  await all();
  // It is seen that the key is gone, so nobody has a reason to press again.
  await expect(said).toContainText(`Take the certificate with the fingerprint ${print} out of every app`);
  await expect(page.getByRole("alert")).toHaveCount(0);
  const [second] = (await login(page, hallkeep)).keys;
  expect(second?.id).not.toBe(stolen?.id);
  await page.setViewportSize({ width: 360, height: 780 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);

  // Whoever does it all the same is told of both: the first is the one that somebody has.
  await page.unroute("**/saml/keys/*");
  await all();
  const both = `the certificates with the fingerprints ${print} and ${second?.certificate.fingerprint}`;
  await expect(said).toContainText(both);
  wiki.stop();
});

test("whoever comes later finds a theft that stopped halfway, and the way to its end", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await ask(page, hallkeep, "POST", "/saml/keys");
  const next = (await login(page, hallkeep)).keys.find((key) => key.state === "next");
  await ask(page, hallkeep, "POST", `/saml/keys/${next?.id}/sign`, {});
  await page.goto(certificate);
  await expect(beside(page)).toContainText("An app that is answered with the new certificate and does not have it lets nobody in.");
  await expect(beside(page)).toContainText(next?.certificate.fingerprint ?? "none");
  await unfold(page, "Somebody else may have its key");
  await page.getByRole("button", { name: "Yes, end the old key now" }).click();
  await expect(page.getByText("An app that does not have the new certificate, which stands below")).toBeVisible();
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([next?.id]);
  wiki.stop();
});

test("after all were turned back, the certificate that was made later is still the new one", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  const { keys } = await login(page, hallkeep);
  const now = keys.find((key) => key.state === "active");
  const old = keys.find((key) => key.state === "former");
  const sign = (id: string | undefined, how: object) =>
    ask(page, hallkeep, "POST", `/saml/keys/${id}/sign`, how);
  await sign(old?.id, {});
  await page.goto(certificate);
  await expect(page.getByText("A new certificate is there, and no app uses it.")).toBeVisible();
  await expect(beside(page)).toContainText(old?.certificate.fingerprint ?? "none");

  // One of them is on the new one again, which signs for no other.
  await sign(now?.id, { app: "wiki" });
  await page.reload();
  await expect(beside(page)).toContainText("1 of 2 apps uses the new certificate");
  await expect(row(page, "Wiki")).toContainText("The new one");
  await expect(row(page, "Notes")).toContainText("The old one");
  await expect(beside(page)).toContainText("An app that is added now gets the old one.");
  expect(await comes()).toContain(inside(now?.certificate.pem ?? "none"));
  await page.goto(certificate);
  await page.getByRole("button", { name: "Give the new one to apps that are added" }).click();
  await expect(page.getByText("An app that is added now gets the new certificate.")).toBeVisible();
  await expect(beside(page)).toContainText("1 of 2 apps uses the new certificate");
  expect((await login(page, hallkeep)).apps_staying.map((app) => app.name)).toEqual(["notes"]);
  await unfold(page, "Change Notes");
  await expect(row(page, "Notes")).toContainText(now?.certificate.fingerprint ?? "none");
  wiki.stop();
});

test("what stopped halfway goes on where it stopped", async ({ hallkeep, device: _, page }) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  const sign = "**/saml/keys/*/sign";
  await page.route(sign, (route) => route.abort());
  await make(page).click();
  await expect(page.getByText("A new certificate is there, and no app uses it.")).toBeVisible();
  await expect(page.getByRole("alert")).toBeVisible();
  await page.unroute(sign);
  await page.getByRole("button", { name: "Go back to one certificate" }).click();
  await expect(page.getByText("The new certificate is gone")).toBeVisible();

  await page.route(sign, (route) => route.abort());
  await make(page).click();
  await expect(page.getByText("A new certificate is there, and no app uses it.")).toBeVisible();
  await page.unroute(sign);
  await page.getByRole("button", { name: "Begin to use it" }).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  expect((await login(page, hallkeep)).keys.length).toBe(2);
  wiki.stop();
});

test("Home and Settings say what is to be done, and only to whoever can do it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, wiki, certificate } = await two(hallkeep, page);
  const db = hallkeep.database;
  const line = page.getByRole("button", { name: /The certificate that apps trust/ });
  const seen = async (says: string, inSettings: string) => {
    await page.goto(home);
    await expect(page.getByText(says)).toBeVisible();
    // The other is their one passkey.
    await expect(title(page)).toHaveText("Two things to do");
    await page.getByRole("link", { name: "See the certificate" }).click();
    await expect(title(page)).toHaveText("The certificate that apps trust");
    await expect(line).toContainText(inSettings);
  };
  await page.goto(home);
  await expect(page.getByRole("list", { name: "What you can do" })).toBeVisible();
  await expect(page.getByRole("link", { name: "See the certificate" })).toHaveCount(0);

  await db`SET session_replication_role = replica`;
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await db`UPDATE saml_keys SET since = now() - interval '8 days' WHERE signs`;
  await seen("2 apps still use the old certificate.", "2 apps still use the old one");
  // The end is read from the certificate itself, so it is the answer that says another one.
  const DAY = 24 * 60 * 60 * 1_000;
  let ends = Date.now() + 3 * DAY;
  await page.route("**/api/v1/organizations/*/saml", async (route) => {
    const answer = await route.fetch();
    const told = await answer.json();
    const old = told.keys.find((key: { state: string }) => key.state === "former");
    if (old.certificate !== null) old.certificate.ends_at = new Date(ends).toISOString();
    await route.fulfill({ response: answer, json: told });
  });
  await seen("The certificate that 2 apps still use ends on", "One that apps use ends on");
  ends = Date.now() - DAY;
  await seen("The certificate that 2 apps still use ended on", "One that apps use ended on");
  await db`UPDATE saml_keys SET private_key = 'nothing' WHERE NOT signs`;
  await seen("Nobody can sign in to 2 apps: the key that they trust does not open.", "It does not open");

  // Whoever may only look reads how it is, and is offered nothing.
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) {
      one.permissions = one.permissions.filter((may: string) => may !== "manage_apps");
    }
    await route.fulfill({ response: answer, json: me });
  });
  await page.goto(home);
  await expect(page.getByRole("list", { name: "What you can do" })).toBeVisible();
  await expect(page.getByRole("link", { name: "See the certificate" })).toHaveCount(0);
  await page.goto(certificate);
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await expect(beside(page).locator("summary")).toHaveCount(0);
  wiki.stop();
});

/** What opens no key: the one that signs, the one beside it, or both. */
const shut = async (hallkeep: Hallkeep, which: "signs" | "NOT signs" | "true") => {
  await hallkeep.database`SET session_replication_role = replica`;
  await hallkeep.database.unsafe(`UPDATE saml_keys SET private_key = 'nothing' WHERE ${which}`);
};
const add = (page: Page, hallkeep: Hallkeep, name: string) => {
  const id = `https://${name}.example.com`;
  const title = `${name.charAt(0).toUpperCase()}${name.slice(1)}`;
  return ask(page, hallkeep, "POST", "/apps", {
    name,
    title,
    saml: { id, addresses: [{ address: `${id}/acs` }] },
  });
};

test("with the key ring lost, one press leads out, and says before what stops", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  // There are two, so a third is not made before one of them is ended.
  await ask(page, hallkeep, "POST", "/saml/keys");
  await shut(hallkeep, "true");
  await page.goto(certificate);
  await expect(beside(page)).toContainText("the keys of both do not open");
  await expect(page.getByText("Somebody else may have its key")).toHaveCount(0);
  await page.getByRole("button", { name: "Make a new certificate and change all 2 apps now" }).click();
  const asked = page.getByRole("alertdialog");
  await expect(asked).toContainText("2 apps (Notes and Wiki): nobody gets in until you put the new");
  await expect(asked).toContainText("They do not come back, also when the key ring is found later.");
  await asked.getByRole("button", { name: "Yes, end both" }).click();
  await expect(page.getByText(/ out of every app that may still have it: Notes, Wiki\./)).toBeVisible();
  const { keys } = await login(page, hallkeep);
  expect(keys.length).toBe(1);
  expect(await comes()).toContain(inside(keys[0]?.certificate.pem ?? "none"));
  wiki.stop();
});

test("one that opens again while somebody reads is not ended", async ({ hallkeep, device: _, page }) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const db = hallkeep.database;
  const [was] = await db`SELECT id, private_key FROM saml_keys`;
  await shut(hallkeep, "true");
  await page.goto(certificate);
  await page.getByRole("button", { name: "Make a new certificate and change all 2 apps now" }).click();
  await db`UPDATE saml_keys SET private_key = ${was?.private_key}`;
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByRole("alert")).toContainText("It opens again");
  await expect(make(page)).toBeVisible();
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([was?.id]);
  wiki.stop();
});

test("a theft waits for a new one that does not open, and the one that opens is not ended", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  const [first] = (await login(page, hallkeep)).keys;
  const theft = page.getByRole("button", { name: /^Yes, .* end the old key/ });
  const way = page.getByRole("button", { name: "End the new certificate, which does not open" });
  await ask(page, hallkeep, "POST", "/saml/keys");
  const next = (await login(page, hallkeep)).keys.find((key) => key.state === "next");
  // No app is answered with it, and then each is.
  for (const isUsed of [false, true]) {
    if (isUsed) {
      await ask(page, hallkeep, "POST", "/saml/keys");
      const { keys } = await login(page, hallkeep);
      const id = keys.find((key) => key.state === "next")?.id;
      await ask(page, hallkeep, "POST", `/saml/keys/${id}/sign`, {});
    }
    await shut(hallkeep, isUsed ? "signs" : "NOT signs");
    await page.goto(certificate);
    await unfold(page, "Somebody else may have its key");
    await expect(beside(page)).toContainText("The new certificate does not open, so no app can go over");
    await expect(theft).toHaveCount(0);
    await expect(page.getByRole("button", { name: "End the old certificate" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Begin to use it" })).toHaveCount(0);
    await way.click();
    const stops = isUsed ? "2 apps (Notes and Wiki): nobody gets in" : "No app is answered with it.";
    await expect(page.getByRole("alertdialog")).toContainText(stops);
    await page.getByRole("button", { name: "Yes, end it" }).click();
    await expect(page.getByText("The certificate that did not open is ended.")).toBeVisible();
    expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([first?.id]);
  }
  expect(await comes()).toContain(inside(first?.certificate.pem ?? "none"));
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await page.getByRole("checkbox", { name: /nobody gets in to these 2/ }).check();
  await theft.click();
  await expect(page.getByText(/ out of every app that may still have it: Notes, Wiki\./)).toBeVisible();
  const left = (await login(page, hallkeep)).keys.map((key) => key.id);
  expect(left.length).toBe(1);
  expect([first?.id, next?.id]).not.toContain(left[0]);
  wiki.stop();
});

test("what is said and ticked holds for the apps as they are now", async ({ hallkeep, device: _, page }) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const [first] = (await login(page, hallkeep)).keys;
  const tick = page.getByRole("checkbox", { name: /nobody gets in to these/ });
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await tick.check();
  // The page has not read of it when the button is pressed.
  await add(page, hallkeep, "ledger");
  await page.getByRole("button", { name: "Yes, change all 2 now and end the old key" }).click();
  await expect(page.getByRole("alert")).toContainText("The apps have changed since you read this");
  await expect(page.getByRole("checkbox", { name: /nobody gets in to these 3/ })).not.toBeChecked();
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([first?.id]);

  // Somebody else has every app go over while the answer is on its way.
  await page.route("**/saml/keys/*/sign", async (route) => {
    const response = await route.fetch();
    const active = (await login(page, hallkeep)).keys.find((key) => key.state === "active");
    await ask(page, hallkeep, "POST", `/saml/keys/${active?.id}/sign`, {});
    await route.fulfill({ response });
  });
  await make(page).click();
  await expect(page.getByText("The new certificate is made. More was changed since.")).toBeVisible();
  await expect(beside(page)).toContainText("All 3 apps are answered with the new certificate");
  await expect(page.getByText("Each app still uses the old one")).toHaveCount(0);

  // No app is on the old one, so its end asks for no tick. Then somebody puts one back to it.
  await page.unroute("**/saml/keys/*/sign");
  await expect(page.getByRole("button", { name: "Yes, end the old key now" })).toBeVisible();
  await ask(page, hallkeep, "POST", `/saml/keys/${first?.id}/sign`, { app: "wiki" });
  await page.getByRole("button", { name: "Yes, end the old key now" }).click();
  await expect(page.getByRole("alert")).toContainText("The apps have changed since you read this");
  await expect(page.getByRole("checkbox", { name: /nobody gets in to Wiki until it has/ })).not.toBeChecked();
  const { keys, apps_staying } = await login(page, hallkeep);
  expect([keys.length, apps_staying.map((app) => app.name)]).toEqual([2, ["wiki"]]);
  wiki.stop();
});

test("it says what it is for, and offers only what can be so", async ({ hallkeep, device: _, page }) => {
  const { home, wiki, certificate } = await two(hallkeep, page);
  const [first] = (await login(page, hallkeep)).keys;
  const away = page.getByRole("button", { name: "Go back to one certificate" });
  await page.goto(certificate);
  await expect(beside(page)).toContainText("It goes into the app's own settings for SAML");
  await expect(beside(page)).toContainText("As long as no app uses the new one, you can go back to one.");
  await make(page).click();
  // What was done is said also while something else on the page is slow to come.
  let goesOn = () => {};
  const waits = new Promise<void>((resolve) => {
    goesOn = resolve;
  });
  await page.route("**/rules", async (route) => {
    await waits;
    await route.fallback();
  });
  await away.click();
  await expect(page.getByText("The new certificate is gone, and each app is answered with the old one")).toBeVisible();
  goesOn();
  await page.unroute("**/rules");
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([first?.id]);

  await make(page).click();
  await expect(away).toBeVisible();
  await add(page, hallkeep, "ledger");
  // Somebody has access to it, and whoever is at the page does not.
  const people = await ask<{ items: { id: string; name: string }[] }>(page, hallkeep, "GET", "/people");
  const mina = people.items.find((one) => one.name === "Mina Okafor")?.id;
  await ask(page, hallkeep, "POST", "/access", { app: "notes", person: mina });
  await page.goto(certificate);
  await expect(row(page, "Ledger")).toContainText("It was added with the new one and never had the old one.");
  await expect(away).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Put Ledger back to the old one" })).toHaveCount(0);
  await unfold(page, "Change Notes");
  await expect(row(page, "Notes")).toContainText("Then ask somebody who has access to Notes");
  await page.getByRole("button", { name: "Notes has it: use the new one" }).click();
  await expect(page.getByText("You have no access to it, so ask somebody who has")).toBeVisible();
  await expect(page.getByRole("link", { name: "Open Notes" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Put Notes back to the old one" })).toBeVisible();

  await row(page, "Wiki").getByRole("button", { name: "Wiki", exact: false }).first().click();
  await expect(title(page)).toContainText("Wiki");
  await page.goto(home);
  wiki.stop();
});

test("whoever comes after a theft reads which certificate to take out", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const gone = page.getByRole("list", { name: "Certificates that were ended" }).getByRole("listitem");
  const ends = async (apps: string) => {
    const [stolen] = (await login(page, hallkeep)).keys;
    await page.goto(certificate);
    await unfold(page, "Somebody else may have its key");
    await page.getByRole("checkbox", { name: /nobody gets in to these 2/ }).check();
    await page.getByRole("button", { name: `Yes, change ${apps} now and end the old key` }).click();
    await expect(page.getByText("The old key is ended here.")).toBeVisible();
    await page.reload();
    return stolen?.certificate ?? { pem: "", fingerprint: "" };
  };
  const first = await ends("all 2");
  // The name is the one that stands in the certificate, by which an app shows it.
  const name = (pem: string) => new X509Certificate(pem).subject.replace("CN=", "");
  await expect(gone).toHaveCount(1);
  await expect(gone).toContainText(name(first.pem));
  await expect(beside(page)).toContainText("whoever has the key to it can sign in there as anybody");
  // The log knows the fingerprint of one that others went over to.
  const second = await ends("all 2");
  await expect(gone).toHaveCount(2);
  await expect(gone.first()).toContainText(name(second.pem));
  await expect(gone.first()).toContainText(second.fingerprint);
  await expect(gone.last()).not.toContainText("Fingerprint");
  wiki.stop();
});

test("Home says when only the one that signs does not open", async ({ hallkeep, device: _, page }) => {
  const { home, wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await shut(hallkeep, "signs");
  await page.goto(home);
  await expect(page.getByText("One of the two certificates for SAML does not open.")).toBeVisible();
  await page.getByRole("link", { name: "See the certificate" }).click();
  // Each app stays with the other, and gets its people in.
  await expect(beside(page)).toContainText("No app is answered with it. 2 apps are answered with the old one");
  await expect(page.getByRole("button", { name: /The certificate that apps trust/ })).toContainText(
    "One of the two does not open",
  );
  wiki.stop();
});

const pair = async (page: Page, hallkeep: Hallkeep) => {
  const { keys } = await login(page, hallkeep);
  return ["active", "former"].map((state) => keys.find((key) => key.state === state)?.id);
};
const went = (page: Page, hallkeep: Hallkeep, id: string | undefined, how: object) =>
  ask(page, hallkeep, "POST", `/saml/keys/${id}/sign`, how);

test("the new one is not said to be gone when it is the one that is left", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await expect(beside(page)).toContainText("If you put it into an app in place of the old one");
  const [now, old] = await pair(page, hallkeep);
  await went(page, hallkeep, now, {});
  await ask(page, hallkeep, "DELETE", `/saml/keys/${old}`);
  await page.getByRole("button", { name: "Go back to one certificate" }).click();
  await expect(page.getByRole("alert")).toContainText("The apps have changed since you read this");
  await expect(beside(page)).toContainText("An app that does not have it lets nobody in");
  await expect(page.getByText("The new certificate is gone")).toHaveCount(0);
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([now]);
  wiki.stop();
});

test("the old one is not ended when the new one no longer opens", async ({ hallkeep, device: _, page }) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  const [now, old] = await pair(page, hallkeep);
  await went(page, hallkeep, now, {});
  await page.goto(certificate);
  await page.getByRole("button", { name: "End the old certificate" }).click();
  await shut(hallkeep, "signs");
  await page.getByRole("button", { name: "Yes, end the old one" }).click();
  await expect(page.getByRole("alert")).toContainText("The other certificate does not open");
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toContain(old);
  wiki.stop();
});

test("the new one is not taken away from an app that went over just then", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await make(page).click();
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  const { keys } = await login(page, hallkeep);
  const now = keys.find((key) => key.state === "active");
  let isMet = false;
  // No `unroute` in here: that lets the request go before the app is changed.
  await page.route("**/saml/keys/*/sign", async (route) => {
    if (!isMet) {
      isMet = true;
      await went(page, hallkeep, now?.id, { app: "wiki" });
    }
    await route.fallback();
  });
  await page.getByRole("button", { name: "Go back to one certificate" }).click();
  await expect(page.getByRole("alert")).toContainText("The key for SAML is in use");
  await expect(row(page, "Wiki")).toContainText("The new one");
  expect(await comes()).toContain(inside(now?.certificate.pem ?? "none"));
  wiki.stop();
});

test("an app that is added while a theft is answered is named before it goes over", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  const [stolen] = (await login(page, hallkeep)).keys;
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await expect(beside(page)).toContainText("end the sessions in the apps themselves");
  await page.getByRole("checkbox", { name: /nobody gets in to these 2/ }).check();
  let isMet = false;
  await page.route("**/saml/keys/*/sign", async (route) => {
    if (!isMet) {
      isMet = true;
      await add(page, hallkeep, "ledger");
    }
    await route.fallback();
  });
  await page.getByRole("button", { name: "Yes, change all 2 now and end the old key" }).click();
  await expect(page.getByText("The old key is not ended yet.")).toBeVisible();
  const halfway = await login(page, hallkeep);
  expect(halfway.apps_staying.map((app) => app.name)).toEqual(["ledger"]);
  await page.getByRole("checkbox", { name: /nobody gets in to Ledger until it has/ }).check();
  await page.getByRole("button", { name: "Yes, change Ledger now and end the old key" }).click();
  await expect(page.getByText("stands below, into each of them: before that")).toBeVisible();
  const said = page.getByText(/ out of every app that may still have it: Ledger, Notes, Wiki\./);
  await expect(said).toContainText("whoever came in with it stays in");
  const { keys } = await login(page, hallkeep);
  expect([keys.length, keys.some((key) => key.id === stolen?.id)]).toEqual([1, false]);
  wiki.stop();
});

test("a new one that no app has yet is not told as if nobody were kept out", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await shut(hallkeep, "true");
  await page.goto(certificate);
  await page.route("**/saml/keys/*", (route) =>
    route.request().method() === "DELETE" ? route.abort() : route.fallback(),
  );
  await page.getByRole("button", { name: "Make a new certificate and change all 2 apps now" }).click();
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  const next = (await login(page, hallkeep)).keys.find((key) => key.state === "active");
  const here = beside(page);
  await expect(here).toContainText("2 apps are answered with the new one, and one that does not have that");
  await expect(here).toContainText("Put it into each that does not. This is the new one:");
  await expect(here).toContainText(next?.certificate.fingerprint ?? "none");
  await expect(here).not.toContainText("all goes on as it was");
  await page.unroute("**/saml/keys/*");
  await page.getByRole("button", { name: "End the old certificate, which does not open" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("lets nobody in now, and that stays so");
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(here).toContainText("One is left, which stands below: an app that does not have it lets nobody in.");
  expect((await login(page, hallkeep)).keys.map((key) => key.id)).toEqual([next?.id]);
  wiki.stop();
});

test("a new one that does not open has a way out also when the old one is past its end", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await add(page, hallkeep, "ledger");
  await ask(page, hallkeep, "POST", "/saml/keys");
  const first = await login(page, hallkeep);
  const next = first.keys.find((key) => key.state === "next")?.id;
  await went(page, hallkeep, next, { apps_stay: true });
  await went(page, hallkeep, next, { app: "ledger" });
  await shut(hallkeep, "signs");
  const ends = new Date(Date.now() - 24 * 60 * 60 * 1_000).toISOString();
  await hallkeep.database`UPDATE saml_keys SET ends_at = ${ends} WHERE NOT signs`;
  // The page has the end from the certificate itself, which nobody can change.
  await page.route("**/api/v1/organizations/*/saml", async (route) => {
    const answer = await route.fetch();
    const told = await answer.json();
    for (const key of told.keys) if (key.state === "former") key.certificate.ends_at = ends;
    await route.fulfill({ response: answer, json: told });
  });
  await page.goto(certificate);
  // Apps that stay with it get in where they do not look at the date, and none can be put elsewhere.
  await expect(beside(page)).toContainText("2 apps (Notes and Wiki) stay with it");
  await expect(page.getByRole("button", { name: /which does not open|Make a new certificate/ })).toHaveCount(0);
  await expect(beside(page)).not.toContainText("go on here");
  // Nor can one go back to the one past its end, though it had that before.
  await expect(row(page, "Ledger")).toContainText("The new one");
  await expect(page.getByRole("button", { name: /^Put .* back to the old one$/ })).toHaveCount(0);

  // What the page says leads out: those that stay are removed, and added again in the end.
  await expect(beside(page)).toContainText("remove those apps from Hallkeep");
  await ask(page, hallkeep, "DELETE", "/apps/notes");
  await ask(page, hallkeep, "DELETE", "/apps/wiki");
  await page.reload();
  await expect(beside(page)).toContainText("Both are ended here, and a new one is made.");
  await page.getByRole("button", { name: "Make a new certificate and change the 1 app now" }).click();
  await page.getByRole("button", { name: "Yes, end both" }).click();
  await expect(page.getByText("stands below, into Ledger: before that")).toBeVisible();
  const { keys } = await login(page, hallkeep);
  expect(keys.length).toBe(1);
  expect(first.keys.map((key) => key.id)).not.toContain(keys[0]?.id);
  wiki.stop();
});

/** The press goes over app by app, and does not come to the last of three. */
const stopsBeforeTheLast = (page: Page) => {
  let n = 0;
  return page.route("**/saml/keys/*/sign", (route) => {
    const isOne = route.request().postData()?.includes('"app"') === true;
    if (isOne) n += 1;
    return isOne && n > 2 ? route.abort() : route.fallback();
  });
};
/** The certificate that stands by itself, with what is said of whoever went over to it. */
const lacks = (page: Page, which: "new" | "old") =>
  beside(page).locator("div", {
    has: page.getByText(`An app that is answered with the ${which} certificate and does not have it lets nobody in.`),
  });

test("with the ring lost, those that went over before it stopped are told of too", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, comes, certificate } = await two(hallkeep, page);
  await add(page, hallkeep, "zulip");
  const db = hallkeep.database;
  const [was] = await db`SELECT id, private_key FROM saml_keys`;
  await shut(hallkeep, "true");
  await page.goto(certificate);
  await stopsBeforeTheLast(page);
  await page.getByRole("button", { name: "Make a new certificate and change all 3 apps now" }).click();
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  const next = (await login(page, hallkeep)).keys.find((key) => key.id !== was?.id);
  const here = beside(page);
  await expect(here).toContainText("Nobody can sign in to 1 app (Zulip), which is answered with it. 2 apps are");
  await expect(here).not.toContainText("all goes on as it was");
  await expect(lacks(page, "new").last()).toContainText(next?.certificate.fingerprint ?? "none");
  await page.unroute("**/saml/keys/*/sign");
  await page.getByRole("button", { name: "End the old certificate, which does not open" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("An app on the other certificate that does not");
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByText("Put it into each app that does not have it: before that")).toBeVisible();
  expect(await comes()).toContain(inside(next?.certificate.pem ?? "none"));
  wiki.stop();
});

test("a theft that is ended after a reload tells of those that went over before it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await add(page, hallkeep, "zulip");
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await page.getByRole("checkbox").check();
  await stopsBeforeTheLast(page);
  await page.getByRole("button", { name: /^Yes, change all 3/ }).click();
  await expect(page.getByText("The old key is not ended yet.")).toBeVisible();
  const next = (await login(page, hallkeep)).keys.find((key) => key.state === "active");
  await expect(lacks(page, "new").last()).toContainText(next?.certificate.fingerprint ?? "none");
  await page.unroute("**/saml/keys/*/sign");
  await page.reload();
  await unfold(page, "Somebody else may have its key");
  await page.getByRole("checkbox").check();
  await page.getByRole("button", { name: /^Yes, change Zulip/ }).click();
  const said = beside(page).getByRole("status").first();
  await expect(said).toContainText("into each app that does not have it, Zulip among them: before that");
  wiki.stop();
});

test("an app that is removed halfway is to lose the old one, and is not to get the new one", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.goto(certificate);
  await unfold(page, "Somebody else may have its key");
  await page.getByRole("checkbox").check();
  let isMet = false;
  await page.route("**/saml/keys/*", async (route) => {
    if (route.request().method() === "DELETE" && !isMet) {
      isMet = true;
      await ask(page, hallkeep, "DELETE", "/apps/notes");
    }
    await route.fallback();
  });
  await page.getByRole("button", { name: /^Yes, change all 2/ }).click();
  const said = beside(page).getByRole("status").first();
  await expect(said).toContainText("out of every app that may still have it: Notes, Wiki.");
  await expect(said).toContainText("into each app that does not have it, Wiki among them: before that");
  wiki.stop();
});

test("those that went back to the old one before it stopped are told of too", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await add(page, hallkeep, "zulip");
  await ask(page, hallkeep, "POST", "/saml/keys");
  const [old, next] = (await login(page, hallkeep)).keys;
  await went(page, hallkeep, next?.id, {});
  await shut(hallkeep, "signs");
  await page.goto(certificate);
  await stopsBeforeTheLast(page);
  await page.getByRole("button", { name: "End the new certificate, which does not open" }).click();
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(beside(page)).toContainText("Nobody can sign in to 1 app (Zulip), which is answered with it.");
  await expect(lacks(page, "old").last()).toContainText(old?.certificate.fingerprint ?? "none");
  wiki.stop();
});

test("it fits a phone and a desk, light and dark, by keyboard", async ({ hallkeep, device: _, page }) => {
  const { wiki, certificate } = await two(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const see = async (name: string) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, `saml-certificate-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  };
  const has = (app: string) => page.getByRole("button", { name: `${app} has it: use the new one` });
  await page.goto(certificate);
  await expect(make(page)).toBeVisible();
  await unfold(page, "Somebody else may have its key");
  await see("one");
  await byKeyboard(page, "the certificate that apps trust", "main");
  await make(page).press("Enter");
  await expect(beside(page)).toContainText("0 of 2 apps use the new certificate");
  await unfold(page, "Change Wiki");
  await see("changing");
  await takesPress(has("Wiki"));
  await has("Wiki").press("Enter");
  await expect(page.getByText("Wiki is answered with the new certificate now.")).toBeVisible();
  await see("changed-one");
  await byKeyboard(page, "changing the certificate", "main");
  await unfold(page, "Change Notes");
  await takesPress(has("Notes"));
  await has("Notes").press("Enter");
  await expect(beside(page)).toContainText("All 2 apps are answered with the new certificate");
  await see("all");
  await shut(hallkeep, "signs");
  await page.reload();
  await unfold(page, "Somebody else may have its key");
  await see("shut");
  await page.getByRole("button", { name: "End the new certificate, which does not open" }).press("Enter");
  await see("shut-asked");
  await page.getByRole("button", { name: "Yes, end it" }).press("Enter");
  await expect(page.getByText("The certificate that did not open is ended.")).toBeVisible();
  await see("ended");
  wiki.stop();
});
