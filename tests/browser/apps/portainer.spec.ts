// Portainer, by templates/apps/portainer.json. scripts/try-app portainer runs it.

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

const password = "seven-green-boats-4711";
let owner: Person;
let settings: Record<string, string>;
let admin: Page;
let token = "";

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

/** Portainer's own answer, asked from the page, with the admin's token when there is one. */
async function api(page: Page, method: string, path: string, body?: unknown, as = token, setup = "") {
  return page.evaluate(
    async ([method, path, body, as, setup]) => {
      const headers: Record<string, string> = { "content-type": "application/json" };
      if (as) headers.authorization = `Bearer ${as}`;
      if (setup) headers["x-setup-token"] = setup;
      const answer = await fetch(`/api${path}`, { method, headers, body: body || undefined, credentials: "omit" });
      return { status: answer.status, body: await answer.json().catch(() => null) };
    },
    [method!, path!, body ? JSON.stringify(body) : "", as, setup] as const,
  );
}

const people = async () =>
  ((await api(admin, "GET", "/users")).body as { Username: string; Role: number }[]).map((one) => ({
    name: one.Username,
    admin: one.Role === 1,
  }));

/** With a password of Portainer's own, in the browser. */
async function signInLocally(page: Page, name = "admin") {
  await page.context().clearCookies();
  await page.goto(`${appUrl}/#!/auth`);
  const other = page.getByText(/Use internal authentication/i);
  const field = page.locator('input[type="password"]');
  await expect(other.or(field).first()).toBeVisible();
  if (await other.isVisible()) await other.click();
  await page.getByPlaceholder(/username/i).or(page.locator("#username")).first().fill(name);
  await field.fill(password);
  await page.getByRole("button", { name: /^Login$/i }).click();
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/#!/auth`);
  await person.page.getByRole("button", { name: /Login with/i }).or(person.page.getByRole("link", { name: /Login with/i })).click();
}

test("the app is added to Hallkeep, and Hallkeep to Portainer, by the template", async ({ browser }) => {
  test.setTimeout(10 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  compose("up", "--detach", "--quiet-pull", "app");
  admin = await (await browser.newContext(browserSettings)).newPage();
  await answers(admin, "/api/system/status");
  // Since some release, the first admin is made only with a token that the log shows.
  const setup = /setup_token=(\S+)/.exec(compose("logs", "--no-log-prefix", "app"))?.[1] ?? "";
  const made = await api(admin, "POST", "/users/admin/init", { Username: "admin", Password: password }, "", setup);
  expect(made.status, JSON.stringify(made.body)).toBe(200);
  token = (await api(admin, "POST", "/auth", { Username: "admin", Password: password })).body.jwt;
  // A second admin, to see what the template says of the others.
  expect((await api(admin, "POST", "/users", { Username: "second-admin", Password: password, Role: 1 })).status).toBe(200);

  await signInLocally(admin);
  await expect(admin).toHaveURL(/#!\/(home|init|wizard)/);
  await admin.goto(`${appUrl}/#!/settings/auth`);
  await admin.getByText("OAuth", { exact: true }).click();
  await admin.getByText("Custom", { exact: true }).click();
  for (const name of ["Use SSO", "Automatic user provisioning"]) {
    const toggle = admin.getByRole("checkbox", { name: new RegExp(name, "i") });
    if ((await toggle.isChecked()) !== (settings[name] === "On")) await admin.locator("label").filter({ hasText: name }).first().click();
  }
  const fields = ["Client ID", "Client secret", "Authorization URL", "Access token URL", "Resource URL", "Redirect URL", "Logout URL", "User identifier", "Scopes"];
  for (const field of fields) {
    // The labels are not tied to their fields, so each is found in its row.
    const label = admin.locator("label", { hasText: new RegExp(`^\\s*${field}`) });
    await admin.locator(".form-group").filter({ has: label }).locator("input").fill(settings[field]!);
  }
  await admin.getByRole("button", { name: /Save settings/i }).click();
  await expect.poll(async () => (await api(admin, "GET", "/settings")).body?.AuthenticationMethod).toBe(3);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/.*#!/(home|init|wizard)`));
  expect(await people()).toContainEqual({ name: "robin@example.com", admin: false });
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  expect((await people()).map((one) => one.name)).not.toContain("sam@example.com");
});

test("with Hallkeep down, the first admin gets back in and no other", async () => {
  compose("stop", "hallkeep");
  const second = await api(admin, "POST", "/auth", { Username: "second-admin", Password: password }, "");
  console.log(`the second admin's password: ${second.status} ${JSON.stringify(second.body)}`);
  expect(second.status).not.toBe(200);
  await signInLocally(admin);
  await expect(admin).toHaveURL(/#!\/(home|init|wizard)/);
  await admin.goto(`${appUrl}/#!/settings/auth`);
  await admin.getByText("Internal", { exact: true }).click();
  await admin.getByRole("button", { name: /Save settings/i }).click();
  await expect.poll(async () => (await api(admin, "GET", "/settings")).body?.AuthenticationMethod).toBe(1);
  expect((await api(admin, "POST", "/auth", { Username: "second-admin", Password: password }, "")).status).toBe(200);
  compose("start", "hallkeep");
});
