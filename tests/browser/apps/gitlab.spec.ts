// GitLab, by templates/apps/gitlab.json. scripts/try-app gitlab runs it.

import { expect, type Page, test } from "@playwright/test";
import {
  addApp,
  appUrl,
  browserSettings,
  compose,
  invite,
  keptOut,
  passkey,
  type Person,
  setUpHallkeep,
} from "./common.ts";
import { gitlabRb, password, startsWith } from "./gitlab.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

let owner: Person;
let admin: Page;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "60", "app"));
});

const api = (page: Page, path: string) =>
  page.evaluate(async (path) => (await fetch(`/api/v4${path}`)).json().catch(() => null), path);

async function signInLocally(page: Page) {
  await page.context().clearCookies();
  await page.goto(`${appUrl}/users/sign_in`);
  await page.getByLabel(/Username or primary email/i).fill("root");
  await page.locator('input[type="password"]').fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect.poll(async () => (await api(page, "/user").catch(() => null))?.username).toBe("root");
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/users/sign_in`);
  await person.page.getByRole("button", { name: "Hallkeep" }).click();
}

test("the app is added to Hallkeep, and Hallkeep to GitLab, by the template", async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  owner = await setUpHallkeep(browser);
  const { settings } = addApp(owner);
  admin = await (await browser.newContext(browserSettings)).newPage();
  await startsWith(admin, gitlabRb(settings));
  await signInLocally(admin);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await expect(owner.page).toHaveURL((url) => url.origin === appUrl && !url.pathname.startsWith("/users/auth"), { timeout: 60_000 });
  await owner.page.waitForLoadState("load");
  console.log(`first sign-in ends at ${owner.page.url()}`);
  const robin = await api(owner.page, "/user");
  expect([robin.email, robin.name, robin.state]).toEqual(["robin@example.com", "Robin Vega", "active"]);
  expect(robin.is_admin).toBeFalsy();
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  const users = (await api(admin, "/users?search=sam@example.com")) as unknown[];
  expect(users).toEqual([]);
});

test("an admin gets back in with their password when Hallkeep is down", async () => {
  compose("stop", "hallkeep");
  await signInLocally(admin);
  expect((await api(admin, "/user")).is_admin).toBe(true);
  compose("start", "hallkeep");
});
