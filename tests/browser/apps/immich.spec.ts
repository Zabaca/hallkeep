// Immich, by templates/apps/immich.json. scripts/try-app immich runs it.

import { expect, type Page, test } from "@playwright/test";
import {
  addApp,
  answers,
  appUrl,
  browserSettings,
  compose,
  hk,
  inside,
  invite,
  keptOut,
  passkey,
  type Person,
  setUpHallkeep,
} from "./common.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

const password = "seven-green-boats-4711";
let owner: Person;
let settings: Record<string, string>;
let admin: Page;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

/** Immich's own answer, asked from the page, with the session that the page has. */
async function api(page: Page, path: string, body?: unknown) {
  return page.evaluate(
    async ([path, body]) => {
      const answer = await fetch(`/api${path}`, {
        method: body ? "POST" : "GET",
        headers: { "content-type": "application/json" },
        body: body || undefined,
      });
      return { status: answer.status, body: await answer.json().catch(() => null) };
    },
    [path, body ? JSON.stringify(body) : ""] as const,
  );
}

async function signInLocally(page: Page) {
  await page.context().clearCookies();
  await page.goto(`${appUrl}/auth/login?autoLaunch=0`);
  await page.locator('input[type="email"]').fill("admin@example.com");
  await page.locator('input[type="password"]').fill(password);
  await page.getByRole("button", { name: "Login", exact: true }).click();
  await expect.poll(async () => (await api(page, "/users/me")).body?.email).toBe("admin@example.com");
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/auth/login`);
  await person.page.getByRole("button", { name: "Sign in with Hallkeep" }).click();
}

const me = async (page: Page) => (await api(page, "/users/me")).body;

/** Opens one part of Authentication Settings. */
async function part(page: Page, name: "OAuth" | "Password Login") {
  await page.goto(`${appUrl}/admin/system-settings`);
  await page.getByRole("button", { name: /Authentication Settings/ }).click();
  await page.getByRole("button", { name: new RegExp(`^${name}`) }).click();
}

test("the app is added to Hallkeep, and Hallkeep to Immich, by the template", async ({ browser }) => {
  test.setTimeout(15 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  compose("up", "--detach", "--quiet-pull", "app");
  const context = await browser.newContext(browserSettings);
  admin = await context.newPage();
  await answers(admin, "/api/server/ping");
  await admin.goto(`${appUrl}/auth/register`);
  const made = await api(admin, "/auth/admin-sign-up", { email: "admin@example.com", password, name: "Local admin" });
  expect(made.status, JSON.stringify(made.body)).toBe(201);
  await signInLocally(admin);

  await part(admin, "OAuth");
  await admin.getByRole("switch", { name: /Login with OAuth/i }).click();
  for (const field of ["issuer_url", "client_id", "client_secret", "scope"]) {
    await admin.getByLabel(new RegExp(`^${field}`, "i")).fill(settings[field]!);
  }
  await admin.getByLabel(/^Button text/i).fill(settings["Button Text"]!);
  await admin.getByRole("switch", { name: /Mobile redirect URI override/i }).click();
  await admin.getByLabel(/^Mobile redirect URI(?! override)/i).fill(settings["Mobile redirect URI"]!);
  await admin.getByRole("button", { name: "Save", exact: true }).first().click();
  await expect.poll(async () => (await api(admin, "/system-config")).body?.oauth?.enabled).toBe(true);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await expect.poll(async () => (await me(owner.page))?.email).toBe("robin@example.com");
  const robin = await me(owner.page);
  expect(robin.name).toBe("Robin Vega");
  expect(robin.isAdmin).toBe(false);
  expect(robin.storageLabel).toBeFalsy();
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  const users = (await api(admin, "/admin/users")).body as { email: string }[];
  expect(users.map((one) => one.email).sort()).toEqual(["admin@example.com", "robin@example.com"]);
});

test("an account with the same address is taken for the person", async ({ browser }) => {
  const made = await api(admin, "/admin/users", { email: "kim@example.com", password, name: "Made in Immich" });
  expect(made.status).toBe(201);
  const kim = await invite(browser, "kim@example.com", "Kim Lund");
  hk("access", "grant", "--app", "immich", "--person", kim.email);
  await signIn(kim);
  await expect.poll(async () => (await me(kim.page))?.email).toBe("kim@example.com");
  expect((await me(kim.page)).id).toBe(made.body.id);
});

test("an admin gets back in when single sign-on was all there was, and Hallkeep is down", async () => {
  await part(admin, "Password Login");
  await admin.getByRole("switch", { name: /Login with email and password/i }).click();
  await admin.getByRole("button", { name: "Save", exact: true }).last().click();
  await expect.poll(async () => (await api(admin, "/system-config")).body?.passwordLogin?.enabled).toBe(false);
  compose("stop", "hallkeep");
  console.log(inside("app", "immich-admin", "enable-password-login"));
  await signInLocally(admin);
  compose("start", "hallkeep");
});
