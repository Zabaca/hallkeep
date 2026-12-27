// Nextcloud, by templates/apps/nextcloud.json. scripts/try-app nextcloud runs it. The app user_oidc
// comes from Nextcloud's own store, so this needs the internet.

import { expect, type Page, test } from "@playwright/test";
import {
  addApp,
  answers,
  appUrl,
  browserSettings,
  compose,
  hk,
  insideAs,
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
let sam: Person;
let settings: Record<string, string>;
let admin: Page;
let robin = "";

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

const occ = (...words: string[]) => insideAs("www-data", "app", "php", "occ", ...words);
/** The people Nextcloud knows: their ids, each with the name it shows. */
const users = () => JSON.parse(occ("user:list", "--output=json")) as Record<string, string>;
const groupsOf = (id: string) => JSON.parse(occ("user:info", id, "--output=json")).groups as string[];

async function signInLocally(page: Page) {
  await page.context().clearCookies();
  await page.goto(`${appUrl}/login?direct=1`);
  await page.getByRole("textbox", { name: /Account name or email|Login/i }).fill("local-admin");
  await page.locator('input[name="password"]').fill(password);
  await page.getByRole("button", { name: /Log in/i }).first().click();
  await expect(page).toHaveURL(/\/apps\//);
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/login`);
  await person.page.getByRole("link", { name: /hallkeep/i }).click();
}

/** A form of the administration can ask for the password once more. */
async function confirmed(page: Page) {
  const again = page.getByRole("dialog").locator('input[type="password"]');
  if (await again.isVisible({ timeout: 3_000 }).catch(() => false)) {
    await again.fill(password);
    await again.press("Enter");
  }
}

test("the app is added to Hallkeep, and Hallkeep to Nextcloud, by the template", async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  compose("up", "--detach", "--quiet-pull", "app");
  const context = await browser.newContext(browserSettings);
  admin = await context.newPage();
  await answers(admin, "/login");
  // Its welcome window covers every page at a first sign-in.
  occ("app:disable", "firstrunwizard");
  occ("app:install", "user_oidc");
  occ("security:certificates:import", "/certs/ca.crt");
  // The template's note: Hallkeep is at a private address here.
  occ("config:system:set", "allow_local_remote_servers", "--type=boolean", "--value=true");
  await signInLocally(admin);
  await admin.goto(`${appUrl}/settings/admin/user_oidc`);
  await admin.getByRole("button", { name: /Register|Add provider/i }).first().click();
  await confirmed(admin);
  const form = admin.getByRole("dialog");
  for (const field of ["Identifier (max 128 characters)", "Client ID", "Client secret", "Discovery endpoint", "Scope"]) {
    await form.getByLabel(field, { exact: true }).fill(settings[field]!);
  }
  await form.getByRole("button", { name: "Submit" }).click();
  await confirmed(admin);
  await expect.poll(() => occ("user_oidc:provider"), { timeout: 30_000 }).toContain("hallkeep");
  console.log(`user_oidc ${occ("config:app:get", "user_oidc", "installed_version").trim()}`);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/(index.php/)?apps/`));
  robin = Object.entries(users()).find(([, name]) => name === "Robin Vega")?.[0] ?? "";
  expect(robin, JSON.stringify(users())).not.toBe("");
  const info = JSON.parse(occ("user:info", robin, "--output=json"));
  expect(info.email).toBe("robin@example.com");
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  expect(Object.values(users())).not.toContain("Sam Ito");
});

test("group provisioning takes out of every group that did not come from Hallkeep", async () => {
  occ("group:add", "kept-here");
  occ("group:adduser", "kept-here", robin);
  occ("group:adduser", "admin", robin);
  hk("group", "add", "staff", "--title", "Staff");
  hk("group", "add-member", "staff", "--person", owner.email);
  await signInLocally(admin);
  await admin.goto(`${appUrl}/settings/admin/user_oidc`);
  await admin.getByRole("button", { name: /Update|Edit/i }).first().click();
  await confirmed(admin);
  await admin.getByRole("dialog").getByText("Use group provisioning.").click();
  await admin.getByRole("dialog").getByRole("button", { name: /Update|Submit/i }).click();
  await confirmed(admin);
  await signIn(owner);
  await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/(index.php/)?apps/`));
  // Out of the group made here and out of admin, and into one that shows the name "staff". Its id is a
  // hash, as the person's is, so a group "admin" of Hallkeep's would not be Nextcloud's admin group.
  const [group, ...others] = groupsOf(robin);
  expect(others).toEqual([]);
  expect(group).toMatch(/^[0-9a-f]{64}$/);
  expect(JSON.parse(occ("group:info", group!, "--output=json")).displayName).toBe("staff");
});

test("an admin gets back in with their password when Hallkeep is down", async () => {
  compose("stop", "hallkeep");
  await signInLocally(admin);
  await admin.goto(`${appUrl}/settings/admin/user_oidc`);
  await expect(admin.locator("body")).toContainText("hallkeep");
  compose("start", "hallkeep");
});
