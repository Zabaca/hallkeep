// Vaultwarden, by templates/apps/vaultwarden.json. scripts/try-app vaultwarden runs it.

import { expect, type Page, test } from "@playwright/test";
import {
  addApp,
  answers,
  appUrl,
  browserSettings,
  compose,
  invite,
  keptOut,
  passkey,
  type Person,
  setUpHallkeep,
} from "./common.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

/** The master password, which Vaultwarden keeps beside single sign-on. */
const master = "seven green boats 4711 kept";
let owner: Person;
let settings: Record<string, string>;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

/** Starts Vaultwarden anew with these variables, and waits until it answers. */
async function start(page: Page, variables: Record<string, string | undefined>) {
  for (const [name, value] of Object.entries(variables)) {
    if (value === undefined) delete process.env[name];
    else process.env[name] = value;
  }
  compose("up", "--detach", "--quiet-pull", "app");
  await answers(page, "/alive");
}

/** The web vault's first page, with the address typed into it, and nothing left of a session before. */
async function loginPage(page: Page) {
  await page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await page.goto(`${appUrl}/alive`);
  await page.evaluate(() => {
    localStorage.clear();
    sessionStorage.clear();
  });
  await page.goto(`${appUrl}/#/login`);
  await page.getByRole("textbox").first().fill("robin@example.com");
}

async function signIn(page: Page) {
  await loginPage(page);
  await page.getByRole("button", { name: /Use single sign-on/i }).click();
}

/** With the address and the master password alone. */
async function signInWithPassword(page: Page) {
  await loginPage(page);
  // The web vault keeps the password behind "Other".
  await page.getByRole("button", { name: "Other", exact: true }).click();
  await page.locator('input[type="password"]').first().fill(master);
  await page.getByRole("button", { name: "Log in", exact: true }).click();
}

const inside = (page: Page) => expect(page).toHaveURL(/#\/(vault|setup-extension)/, { timeout: 60_000 });

test("the app is added to Hallkeep, and Hallkeep to Vaultwarden, by the template", async ({ browser }) => {
  test.setTimeout(15 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  const page = await (await browser.newContext(browserSettings)).newPage();
  const { SSO_ONLY: _, SSO_PKCE: __, ...needed } = settings;
  await start(page, needed);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner.page);
  await passkey(owner.page);
  // The master password, and the same again.
  await owner.page.locator('input[type="password"]').first().fill(master);
  await owner.page.locator('input[type="password"]').nth(1).fill(master);
  const breaches = owner.page.getByRole("checkbox", { name: /breaches/i });
  if (await breaches.isChecked()) await breaches.uncheck();
  await owner.page.getByRole("button", { name: /Create account|Set password|Save/i }).click();
  await inside(owner.page);
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await sam.page.goto(`${appUrl}/#/login`);
  await sam.page.getByRole("textbox").first().fill("sam@example.com");
  await sam.page.getByRole("button", { name: /Use single sign-on/i }).click();
  await keptOut(sam.page);
});

test("with single sign-on only, the master password alone is refused", async () => {
  await start(owner.page, { SSO_ONLY: settings.SSO_ONLY });
  await loginPage(owner.page);
  // The page offers nothing else, and the server refuses a password that is sent without it.
  await expect(owner.page.getByRole("button", { name: /Use single sign-on/i })).toBeVisible();
  await expect(owner.page.getByRole("button", { name: "Other", exact: true })).toHaveCount(0);
  const said = await owner.page.evaluate(async () => {
    const body = new URLSearchParams({ grant_type: "password", username: "robin@example.com", password: "any" });
    const answer = await fetch("/identity/connect/token", { method: "POST", body });
    return `${answer.status} ${await answer.text()}`;
  });
  expect(said).toContain("SSO sign-in is required");
});

test("the vault is reached again when Hallkeep is down, by turning SSO_ONLY off", async () => {
  compose("stop", "hallkeep");
  await start(owner.page, { SSO_ONLY: "false" });
  await signInWithPassword(owner.page);
  await inside(owner.page);
  compose("start", "hallkeep");
});
