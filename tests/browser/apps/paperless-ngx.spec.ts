// Paperless-ngx, by templates/apps/paperless-ngx.json. scripts/try-app paperless-ngx runs it.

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
let settings: Record<string, string>;
let admin: Page;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

/** What Paperless-ngx has of everyone but its own helpers: name, address, superuser and groups. */
function people(): { username: string; email: string; admin: boolean; groups: string[] }[] {
  const code = [
    "import json; from django.contrib.auth.models import User",
    "print(json.dumps([dict(username=u.username, email=u.email, admin=u.is_superuser,",
    "groups=[g.name for g in u.groups.all()]) for u in User.objects.exclude(username__in=['consumer','AnonymousUser'])]))",
  ].join("\n").replace(",\ngroups", ", groups");
  const said = insideAs("paperless", "app", "python3", "manage.py", "shell", "-c", code);
  return JSON.parse(said.trim().split("\n").at(-1)!);
}
const robin = () => people().find((one) => one.email === "robin@example.com");

/** Starts Paperless-ngx anew with these variables, and waits until it answers. */
async function start(variables: Record<string, string | undefined>) {
  for (const [name, value] of Object.entries(variables)) {
    if (value === undefined) delete process.env[name];
    else process.env[name] = value;
  }
  compose("up", "--detach", "--quiet-pull", "app");
  await answers(admin, "/accounts/login/");
}

async function signInLocally(page: Page, path = "/accounts/login/") {
  await page.context().clearCookies();
  await page.goto(`${appUrl}${path}`);
  await page.locator('input[type="password"]').fill(password);
  await page.locator('input[type="text"]').first().fill("local-admin");
  await page.getByRole("button", { name: /^(Sign in|Log in)$/i }).click();
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/accounts/login/`);
  await person.page.getByRole("link", { name: /Hallkeep/ }).or(person.page.getByRole("button", { name: /Hallkeep/ })).click();
}

test("the app is added to Hallkeep, and Hallkeep to Paperless-ngx, by the template", async ({ browser }) => {
  test.setTimeout(15 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  admin = await (await browser.newContext(browserSettings)).newPage();
  const { PAPERLESS_DISABLE_REGULAR_LOGIN: _, PAPERLESS_SOCIAL_AUTO_SIGNUP: __, ...needed } = settings;
  await start(needed);
  await signInLocally(admin);
  await expect(admin).toHaveURL(/\/dashboard/);
});

test("the owner signs in through Hallkeep for the first time, with what is needed only", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/`));
  await owner.page.waitForLoadState("networkidle");
  console.log(`first sign-in ends at ${owner.page.url()}: ${JSON.stringify(people())}`);
});

test("with the automatic sign-up, the account is made from what Hallkeep says", async () => {
  await start({ PAPERLESS_SOCIAL_AUTO_SIGNUP: settings.PAPERLESS_SOCIAL_AUTO_SIGNUP });
  await signIn(owner);
  await expect(owner.page).toHaveURL(/\/dashboard/);
  console.log(`people: ${JSON.stringify(people())}`);
  expect(robin()?.admin).toBe(false);
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  expect(people().map((one) => one.email)).not.toContain("sam@example.com");
});

test("the admin group gives and takes the role, and takes it from the last admin too", async ({ browser }) => {
  const providers = JSON.parse(settings.PAPERLESS_SOCIALACCOUNT_PROVIDERS!);
  providers.openid_connect.SCOPE = ["openid", "profile", "email", "groups"];
  hk("group", "add", "paperless-admins", "--title", "Paperless admins");
  hk("group", "add-member", "paperless-admins", "--person", owner.email);
  await start({
    PAPERLESS_SOCIALACCOUNT_PROVIDERS: JSON.stringify(providers),
    PAPERLESS_SOCIAL_ACCOUNT_SYNC_GROUPS: "true",
    PAPERLESS_SOCIAL_ACCOUNT_SYNC_SUPERUSER_GROUP: "paperless-admins",
  });
  await signIn(owner);
  await expect(owner.page).toHaveURL(/\/dashboard/);
  expect(robin()?.admin).toBe(true);

  // An account that this very sign-in makes has the role at once.
  const kim = await invite(browser, "kim@example.com", "Kim Lund");
  hk("access", "grant", "--app", "paperless-ngx", "--person", kim.email);
  hk("group", "add-member", "paperless-admins", "--person", kim.email);
  const isAdmin = () => people().find((one) => one.email === kim.email)?.admin;
  await signIn(kim);
  await expect(kim.page).toHaveURL(/\/dashboard/);
  expect(isAdmin()).toBe(true);
  hk("group", "remove-member", "paperless-admins", "--person", kim.email);
  await signIn(kim);
  await expect(kim.page).toHaveURL(/\/dashboard/);
  expect(isAdmin()).toBe(false);

  // Alone as an admin: the account of its own goes.
  insideAs("paperless", "app", "python3", "manage.py", "shell", "-c",
    "from django.contrib.auth.models import User; User.objects.filter(username='local-admin').update(is_superuser=False)");
  hk("group", "remove-member", "paperless-admins", "--person", owner.email);
  await signIn(owner);
  await expect(owner.page).toHaveURL(/\/dashboard/);
  expect(people().filter((one) => one.admin)).toEqual([]);
  insideAs("paperless", "app", "python3", "manage.py", "shell", "-c",
    "from django.contrib.auth.models import User; User.objects.filter(username='local-admin').update(is_superuser=True)");
});

test("an admin gets back in when single sign-on was all there was, and Hallkeep is down", async () => {
  await start({ PAPERLESS_DISABLE_REGULAR_LOGIN: settings.PAPERLESS_DISABLE_REGULAR_LOGIN });
  await admin.context().clearCookies();
  await admin.goto(`${appUrl}/accounts/login/`);
  await expect(admin.locator('input[type="password"]')).toHaveCount(0);
  compose("stop", "hallkeep");
  // The Django admin sends to the same page, so it is no way back. A password still gets a token of the API.
  await admin.goto(`${appUrl}/admin/login/`);
  await expect(admin).toHaveURL(new RegExp(`^${appUrl}/accounts/login/`));
  await expect(admin.locator('input[type="password"]')).toHaveCount(0);
  const token = await admin.evaluate(async (password) => {
    const body = new URLSearchParams({ username: "local-admin", password });
    return (await fetch("/api/token/", { method: "POST", body })).status;
  }, password);
  expect(token).toBe(200);
  await start({ PAPERLESS_DISABLE_REGULAR_LOGIN: undefined });
  await signInLocally(admin);
  await expect(admin).toHaveURL(/\/dashboard/);
  compose("start", "hallkeep");
});
