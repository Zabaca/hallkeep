// Grafana, by templates/apps/grafana.json, every setting of it as a variable of the environment.
// scripts/try-app grafana runs it. tests/browser/grafana.spec.ts is of examples/grafana.

import { expect, type Page, test } from "@playwright/test";
import {
  addApp,
  answers,
  appUrl,
  browserSettings,
  compose,
  hk,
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

/** Grafana's own answer, asked from the page, with the session that the page has. */
async function api(page: Page, method: string, path: string, body?: unknown) {
  return page.evaluate(
    async ([method, path, body]) => {
      const answer = await fetch(path!, {
        method,
        headers: { "content-type": "application/json" },
        body: body || undefined,
      });
      return { status: answer.status, body: await answer.json().catch(() => null) };
    },
    [method, path, body ? JSON.stringify(body) : ""] as const,
  );
}

async function signInLocally(page: Page) {
  await page.context().clearCookies();
  await page.goto(`${appUrl}/login`);
  await page.locator('input[name="user"]').fill("local-admin");
  await page.locator('input[name="password"]').fill(password);
  await page.getByRole("button", { name: /Log in/i }).click();
  // Asked while the page is still on its way, the question is lost, and asked again.
  const login = () => api(page, "GET", "/api/user").then((answer) => answer.body?.login, () => null);
  await expect.poll(login).toBe("local-admin");
}

async function signIn(person: Person) {
  await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
  await person.page.goto(`${appUrl}/login`);
  await person.page.getByRole("link", { name: "Sign in with Hallkeep" }).click();
}

/** Who Grafana says the owner is, and what they may do there. */
async function seen() {
  await expect(owner.page).toHaveURL((url) => url.origin === appUrl && !url.pathname.startsWith("/login"));
  await owner.page.waitForLoadState("networkidle");
  await expect.poll(async () => (await api(owner.page, "GET", "/api/user")).body?.email).toBe("robin@example.com");
  const user = (await api(owner.page, "GET", "/api/user")).body;
  const [{ role }] = (await api(owner.page, "GET", "/api/user/orgs")).body;
  return { id: user.id as number, name: user.name as string, login: user.login as string, role: role as string };
}

test("the app is added to Hallkeep, and Hallkeep to Grafana, by the template", async ({ browser }) => {
  test.setTimeout(10 * 60_000);
  owner = await setUpHallkeep(browser);
  ({ settings } = addApp(owner));
  for (const [field, value] of Object.entries(settings)) {
    const name = field === "root_url" ? "GF_SERVER_ROOT_URL" : `GF_AUTH_GENERIC_OAUTH_${field.toUpperCase()}`;
    process.env[name] = value;
  }
  compose("up", "--detach", "--quiet-pull", "app");
  admin = await (await browser.newContext(browserSettings)).newPage();
  await answers(admin, "/api/health");
  await signInLocally(admin);
});

test("the owner signs in through Hallkeep for the first time", async () => {
  await owner.context.clearCookies();
  await signIn(owner);
  await passkey(owner.page);
  const robin = await seen();
  expect(robin.name).toBe("Robin Vega");
  expect(robin.role).toBe("Viewer");
  // login_attribute_path: what never changes, and not the address.
  expect(robin.login).toMatch(/^[0-9a-f-]{36}$/);
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await signIn(sam);
  await keptOut(sam.page);
  const users = (await api(admin, "GET", "/api/users")).body as { email: string }[];
  expect(users.map((one) => one.email)).not.toContain("sam@example.com");
});

test("each sign-in sets the role from the group, over what was set by hand", async () => {
  hk("group", "add", "grafana-admins", "--title", "Grafana admins");
  hk("group", "add-member", "grafana-admins", "--person", owner.email);
  await signIn(owner);
  const robin = await seen();
  expect(robin.role).toBe("Admin");
  hk("group", "remove-member", "grafana-admins", "--person", owner.email);
  await signIn(owner);
  expect((await seen()).role).toBe("Viewer");
  const set = await api(admin, "PATCH", `/api/org/users/${robin.id}`, { role: "Editor" });
  console.log(`a role set by hand: ${set.status} ${JSON.stringify(set.body)}`);
  await signIn(owner);
  expect((await seen()).role).toBe("Viewer");
});

test("an admin gets back in with their password when Hallkeep is down", async () => {
  compose("stop", "hallkeep");
  await signInLocally(admin);
  expect((await api(admin, "GET", "/api/user")).body.isGrafanaAdmin).toBe(true);
  compose("start", "hallkeep");
});
