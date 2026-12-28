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

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

const password = "seven-green-boats-4711";
const release = "https://github.com/christiaangoossens/hass-oidc-auth/releases/download/v1.4.0/hass-oidc-auth.zip";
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

/** configuration.yaml, with each setting of the template under auth_oidc. A dot is one step down. */
function configuration(values: Record<string, string>): string {
  const tree: Record<string, unknown> = {};
  for (const [field, value] of Object.entries(values)) {
    const [first, second] = field.split(".");
    if (second) (tree[first!] ??= {}) && ((tree[first!] as Record<string, string>)[second] = value);
    else tree[first!] = value;
  }
  const yaml = (value: unknown) => (String(value).startsWith("[") ? String(value) : JSON.stringify(value));
  const under = Object.entries(tree).flatMap(([name, value]) =>
    typeof value === "object"
      ? [`  ${name}:`, ...Object.entries(value as object).map(([inner, one]) => `    ${inner}: ${yaml(one)}`)]
      : [`  ${name}: ${yaml(value)}`],
  );
  return [
    "default_config:",
    // Home Assistant takes nothing from a proxy that it was not told of.
    "http:",
    "  use_x_forwarded_for: true",
    "  trusted_proxies: [10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16]",
    "auth_oidc:",
    ...under,
    "  network:",
    "    tls_ca_path: /certs/ca.crt",
    "",
  ].join("\n");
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
  // Before the first start: Home Assistant reads http from configuration.yaml that once only.
  const prepare = [
    "mkdir -p /config/custom_components/auth_oidc",
    `curl -sSL ${release} -o /tmp/auth_oidc.zip`,
    "unzip -oq /tmp/auth_oidc.zip -d /config/custom_components/auth_oidc",
    'printf %s "$1" > /config/configuration.yaml',
  ].join(" && ");
  compose("run", "--rm", "--no-deps", "-T", "--entrypoint", "sh", "app", "-c", prepare, "sh", configuration(settings));
  compose("up", "--detach", "--quiet-pull", "app");
  const page = await (await browser.newContext(browserSettings)).newPage();
  await answers(page, "/manifest.json");

  // An owner of Home Assistant's own, made as its first screen makes one, and the rest of the set-up.
  const made = await page.evaluate(
    async ([origin, password]) => {
      const post = async (path: string, body: unknown, token?: string, form?: boolean) => {
        const headers: Record<string, string> = form ? {} : { "content-type": "application/json" };
        if (token) headers.authorization = `Bearer ${token}`;
        const answer = await fetch(path, { method: "POST", headers, body: form ? new URLSearchParams(body as Record<string, string>) : JSON.stringify(body) });
        return { status: answer.status, body: await answer.json().catch(() => null) };
      };
      const client = `${origin}/`;
      const user = await post("/api/onboarding/users", { client_id: client, name: "Local admin", username: "local-admin", password, language: "en" });
      const token = (await post("/auth/token", { grant_type: "authorization_code", code: user.body?.auth_code, client_id: client }, undefined, true)).body?.access_token;
      const steps = [
        await post("/api/onboarding/core_config", {}, token),
        await post("/api/onboarding/analytics", {}, token),
        await post("/api/onboarding/integration", { client_id: client, redirect_uri: `${client}?auth_callback=1` }, token),
      ];
      return [user.status, ...steps.map((one) => one.status)];
    },
    [appUrl, password] as const,
  );
  expect(made).toEqual([200, 200, 200, 200]);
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
