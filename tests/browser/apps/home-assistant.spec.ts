// Home Assistant, by templates/apps/home-assistant.json. scripts/try-app home-assistant runs it.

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
import { configuration, password, putsIn, setsItUp } from "./home-assistant.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

let owner: Person;
let settings: Record<string, string>;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

/** The people Home Assistant has, with their groups, as it keeps them. */
function people(): { name: string; admin: boolean }[] {
  // It writes the file a little after the change, and not at all before the first one.
  const said = inside("app", "sh", "-c", "cat /config/.storage/auth 2>/dev/null || true");
  const kept = said ? JSON.parse(said).data : { users: [] };
  return (kept.users as { name: string; system_generated: boolean; group_ids: string[] }[])
    .filter((one) => !one.system_generated)
    .map((one) => ({ name: one.name, admin: one.group_ids.includes("system-admin") }));
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(appUrl);
  await person.page.evaluate(() => localStorage.clear());
  // The page may be on its way elsewhere by itself, which cuts off a visit begun meanwhile.
  await expect(() => person.page.goto(appUrl)).toPass({ timeout: 30_000 });
  await person.page.getByRole("link", { name: /Login with Hallkeep/ }).or(person.page.getByRole("button", { name: /Login with Hallkeep/ })).click();
}

/** Signed in, the frontend keeps its tokens in the browser. */
const signedIn = (page: Page) =>
  expect.poll(() => page.evaluate(() => localStorage.getItem("hassTokens") !== null).catch(() => false), { timeout: 60_000 }).toBe(true);

test("the app is added to Hallkeep, and Hallkeep to Home Assistant, by the template", async ({ browser }) => {
  test.setTimeout(15 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  hk("group", "add", "home-admins", "--title", "Home admins");
  hk("group", "add", "home-users", "--title", "Home users");
  hk("group", "add-member", "home-admins", "--person", owner.email);
  putsIn(configuration(settings));
  compose("up", "--detach", "--quiet-pull", "app");
  const page = await (await browser.newContext(browserSettings)).newPage();
  await answers(page, "/manifest.json");

  await setsItUp(page);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await signedIn(owner.page);
  await expect.poll(people, { timeout: 30_000 }).toContainEqual({ name: "Robin Vega", admin: true });
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  expect(people().map((one) => one.name)).not.toContain("Sam Ito");
});

test("the roles count when the account is first made, and whoever is in neither group is turned away", async ({ browser }) => {
  hk("group", "remove-member", "home-admins", "--person", owner.email);
  hk("group", "add-member", "home-users", "--person", owner.email);
  await signIn(owner);
  await signedIn(owner.page);
  expect(people()).toContainEqual({ name: "Robin Vega", admin: true });

  const kim = await invite(browser, "kim@example.com", "Kim Lund");
  hk("access", "grant", "--app", "home-assistant", "--person", kim.email);
  await signIn(kim);
  await expect(kim.page.locator("body")).toContainText("User is not in the correct group to access Home Assistant");
  expect(people().map((one) => one.name)).not.toContain("Kim Lund");
});

test("an admin gets back in with their password when Hallkeep is down", async ({ browser }) => {
  compose("stop", "hallkeep");
  const page = await (await browser.newContext(browserSettings)).newPage();
  await page.goto(appUrl);
  await page.getByRole("link", { name: /Alternative sign-in|other|local|password/i }).or(page.getByRole("button", { name: /Alternative sign-in|other|local|password/i })).first().click();
  await page.getByRole("textbox", { name: /Username/i }).fill("local-admin");
  await page.locator('input[type="password"]').fill(password);
  await page.getByRole("button", { name: /Log in/i }).click();
  await signedIn(page);
  compose("start", "hallkeep");
});
