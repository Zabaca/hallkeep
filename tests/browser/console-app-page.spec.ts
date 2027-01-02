// An app's own page: where the focus goes, what is said beside what, and that nothing moves under a finger.

import type { Page } from "@playwright/test";
import { ask, beside, held, northwind } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const path = (hallkeep: Hallkeep, rest: string) =>
  `${hallkeep.address}/api/v1/organizations/northwind-dental${rest}`;

/** Turned off by the API, which asks for the version that was read. */
async function turnOff(page: Page, hallkeep: Hallkeep, app: string) {
  const { version } = await ask<{ version: number }>(page, hallkeep, "GET", `/apps/${app}`);
  const answer = await page.request.patch(path(hallkeep, `/apps/${app}`), {
    headers: { origin: hallkeep.address, "if-match": `"${version}"` },
    data: { enabled: false },
  });
  expect(answer.ok()).toBe(true);
}

test("after an app is turned on, the focus is where it says how it stands", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "POST", "/saml/keys", {});
  const saml = await ask(page, hallkeep, "POST", "/apps", {
    name: "crm",
    title: "Crm",
    saml: { id: "https://crm.example.com", addresses: [{ address: "https://crm.example.com/acs" }] },
  });
  for (const [app, title] of [
    [apps.get("wiki") ?? "", "Wiki"],
    [saml.id, "Crm"],
  ] as const) {
    await turnOff(page, hallkeep, app);
    await page.goto(`${home}/apps?open=app.${app}`);
    const on = page.getByRole("button", { name: `Turn ${title} on` });
    await on.focus();
    await page.keyboard.press("Enter");
    await expect(on).toHaveCount(0);
    await expect(beside(page).locator("div[tabindex='-1']:focus")).toBeVisible();
  }
});

test("a command says what ADDRESS stands for, and why there is none to copy", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  const app = await ask(page, hallkeep, "POST", "/apps", {
    name: "notes",
    title: "Ana's notes",
    oidc: { redirect_addresses: ["https://notes.example.com/a!b"] },
  });
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await beside(page).getByText("It asks for more addresses").click();
  await expect(beside(page).getByText("hallkeep app add notes --public --redirect ADDRESS")).toBeVisible();
  await expect(beside(page)).toContainText(
    "ADDRESS stands for https://notes.example.com/a!b. Not every shell reads it the same",
  );
  await beside(page).getByRole("button", { name: "Copy as" }).click();
  const copies = page.getByRole("dialog");
  await expect(copies).toContainText("No command: not every shell would read it the same. The file has all of it.");
  await expect(copies).toContainText("[apps.notes]");
  await page.keyboard.press("Escape");
  await expect(copies).toHaveCount(0);
  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 900 });
    await held(page, "app-page-address", `${width}-${colorScheme}`, true);
  }
});

test("what a template says first stands on the page of the app that was added by it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.gitlab`);
  await page.getByLabel("GitLab's address").fill("https://gitlab.example.com");
  await page.getByRole("button", { name: /^Add GitLab/ }).click();
  await expect(beside(page).getByText(/^Leave omniauth_auto_link_user out unless/)).toBeVisible();
  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 900 });
    await held(page, "app-page-first", `${width}-${colorScheme}`, true);
  }
});

/** Stops the page's own clock, so that no wait of its own ends by itself: `runFor` lets one pass. */
async function stopClock(page: Page) {
  const now = Date.now();
  await page.clock.install({ time: now });
  await page.clock.pauseAt(now + 1_000);
}

test("what stands under who may open an app comes once that is all there, or after a moment", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  for (const name of ["Desk", "Rota"]) {
    await ask(page, hallkeep, "POST", "/apps", {
      name: name.toLowerCase(),
      title: name,
      oidc: { redirect_addresses: [`https://${name.toLowerCase()}.example.com/callback`] },
    });
  }
  let come = () => {};
  const gate = new Promise<void>((resolve) => (come = resolve));
  // The groups that are offered come last of all, and take the most room.
  await page.route(OFFERED, async (route) => {
    await gate;
    await route.fallback();
  });
  await page.goto(`${home}/apps`);
  const open = (name: string) =>
    page.getByRole("list", { name: "Apps", exact: true }).getByRole("button", { name }).click();
  await expect(page.getByRole("list", { name: "Apps", exact: true })).toContainText("Rota");
  await stopClock(page);

  // One that does not come holds what stands below for a moment only.
  await open("Rota");
  await expect(beside(page).getByLabel("Let someone in")).toBeVisible();
  await expect(beside(page).locator("details.advanced")).toHaveCount(0);
  await page.clock.runFor(1_500);
  await expect(beside(page).getByRole("heading", { name: "Paste these into Rota" })).toBeVisible();
  await expect(beside(page).locator("details.advanced").first()).toBeVisible();

  // Nor is the moment waited for once it has come: the page's clock stands still here.
  await open("Desk");
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Desk");
  await expect(beside(page).locator("details.advanced")).toHaveCount(0);
  come();
  await expect(beside(page).locator("details.advanced").first()).toBeVisible();
  await page.unrouteAll({ behavior: "ignoreErrors" });
});

test("an app that only another organization can open says whose nobody can", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await hallkeep.agentsWaitForNobody();
  const here = (await ask(page, hallkeep, "GET", "")).id;
  hallkeep.run("organization", "create", "Lakeside Software", "--owner", "june@example.com");
  hallkeep.manage("lakeside-software");
  await hallkeep.agentsWaitForNobody();
  hallkeep.run("app", "add", "notes", "--title", "Notes", "--redirect", "https://notes.example.com/callback");
  hallkeep.run("offer", "make", "notes", "--to", here);

  // Home names an offer that waits, beside what else is to do.
  await page.goto(home);
  const offer = page.getByText('The organization "Lakeside Software" offers you "Notes".');
  await expect(offer).toBeVisible();
  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 900 });
    await held(page, "home-offer", `${width}-${colorScheme}`, true);
  }
  await page.getByRole("link", { name: "Accept or refuse it" }).click();
  await expect(page.getByRole("button", { name: "Accept Notes" })).toBeVisible();

  const apps = page.getByRole("list", { name: "Apps", exact: true });
  await expect(apps.getByRole("listitem").filter({ hasText: "Grafana" })).not.toContainText("Nobody");
  await ask(page, hallkeep, "POST", "/apps", {
    name: "empty",
    title: "Empty",
    oidc: { redirect_addresses: ["https://empty.example.com/callback"] },
  });
  await page.reload();
  await expect(apps.getByRole("listitem").filter({ hasText: "Empty" })).toContainText(
    "Nobody of Northwind Dental can use it",
  );
});

test("offers whose read hangs do not hold the list of apps", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.route(/\/organizations\/[^/]+\/offers(\?|$)/, () => {});
  await page.goto(`${home}/apps`);
  await expect(page.getByRole("list", { name: "Apps", exact: true })).toContainText("Wiki", { timeout: 10_000 });
  await page.goto(home);
  await expect(page.getByRole("list", { name: "What you can do" })).toBeVisible({ timeout: 10_000 });
  await page.unrouteAll({ behavior: "ignoreErrors" });
});

test("a private key is not left standing in the box for metadata", async ({ hallkeep, device: _, page }) => {
  await northwind(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any-saml`);
  const box = page.getByLabel("Its metadata: the link, or the text of the file");
  for (const [pasted, said] of [
    ["MIIEvQIBADANBgkqhkiG9w0BAQEFAASC\n-----END PRIVATE KEY-----", "This is a private key"],
    [`MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ${"a".repeat(30)}`, "This is a certificate or a private key"],
  ] as const) {
    await box.fill(pasted);
    await page.getByRole("button", { name: "Read it" }).click();
    await expect(beside(page).getByRole("alert")).toContainText(said);
    await expect(box).toHaveValue("");
  }
  await box.fill("handbook");
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(beside(page).getByRole("alert")).toContainText("This is neither a link nor the text of a file.");
  await expect(box).toHaveValue("handbook");
});

/** The groups that are offered under "Who can use it", whose answer never comes. */
const OFFERED = /\/organizations\/[^/]+\/groups\?limit=[45](&|$)/;

/** What the browser asked before it left the page, which is answered with yes. */
function asks(page: Page): string[] {
  const asked: string[] = [];
  page.on("dialog", (dialog) => {
    asked.push(dialog.type());
    void dialog.accept();
  });
  return asked;
}

for (const [setting, shown] of [
  ["Yes", "Copy the client secret now"],
  ["No, it has none", "Copy the proxy key now"],
] as const) {
  test(`${shown}: on the screen, and leaving asks, while the groups are still read`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    await northwind(hallkeep, page);
    await page.route(OFFERED, () => {});
    const asked = asks(page);
    await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
    await page.getByLabel("What is it called?").fill("Rota");
    await page.getByLabel("Its address").fill("rota.example.com");
    await page.getByLabel(setting, { exact: true }).check();
    await page.getByRole("group", { name: /Who can use it/ }).getByRole("checkbox").first().uncheck();
    // Stopped, the moment for which the page waits never passes: this step waits for nothing.
    await stopClock(page);
    await page.getByRole("button", { name: "Add the app" }).click();
    await expect(beside(page).getByRole("heading", { name: /Who can use it/ })).toBeVisible();
    await expect(page.getByRole("heading", { name: shown })).toBeVisible();
    await expect(beside(page).locator("details.advanced")).toHaveCount(0);
    await page.reload();
    expect(asked).toContain("beforeunload");
    await page.unrouteAll({ behavior: "ignoreErrors" });
  });
}

test("a secret made anew for an app that nobody may open is on the screen, and leaving asks", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await ask(page, hallkeep, "POST", "/apps", {
    name: "rota",
    title: "Rota",
    oidc: { redirect_addresses: ["https://rota.example.com/callback"] },
  });
  const asked = asks(page);
  await page.goto(`${home}/apps?open=app.${app.id}`);
  const renew = beside(page).getByRole("button", { name: "Make a new one" });
  await expect(renew).toBeVisible();
  // From now on nothing more of who may open it comes.
  await page.route(OFFERED, () => {});
  await renew.click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Yes, make a new secret" }).click();
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  await page.reload();
  expect(asked).toContain("beforeunload");
  await page.unrouteAll({ behavior: "ignoreErrors" });
});
