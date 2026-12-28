// Adding an app that Hallkeep knows: find it, give its address, put what stands there into it.

import type { Page } from "@playwright/test";
import { ask, beside, held, northwind, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

test.use({ permissions: ["clipboard-read", "clipboard-write"] });

interface Made {
  name: string;
  title: string;
  grants: number;
  launch_address: string | null;
  oidc: { redirect_addresses: string[]; groups_in_id_token: boolean; offline_access: boolean };
  settings: { client_id: string };
}

const rows = (page: Page) => page.getByRole("list", { name: "Apps that can be added" }).getByRole("listitem");
const find = (page: Page) => page.getByLabel("Which app is it?");
const settings = (page: Page, app: string) => page.getByRole("list", { name: `What to put into ${app}` });
const setting = (page: Page, app: string, field: string) =>
  settings(page, app)
    .getByRole("listitem")
    .filter({ has: page.locator(".put-field code", { hasText: new RegExp(`^${field}$`) }) });

async function copy(page: Page, what: string): Promise<string> {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
}

test("an app is found by typing, added with its address, and what to put where is copied", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await expect(title(page)).toHaveText("Add an app");
  // Any app stands first, and those that cannot be added say why and are not buttons.
  await expect(rows(page).first().getByRole("button")).toContainText("Any app with OpenID Connect");
  const microsoft = rows(page).filter({ hasText: "Microsoft 365" });
  await expect(microsoft).toContainText("Cannot be added yet.");
  await expect(microsoft.getByRole("button")).toHaveCount(0);
  // An app with SAML has no form here yet.
  const slack = rows(page).filter({ hasText: "Slack" });
  await expect(slack).toContainText('"hallkeep app templates slack" says how it is added.');
  await expect(slack.getByRole("button")).toHaveCount(0);

  await find(page).fill("immi");
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByRole("status").filter({ hasText: "that Hallkeep knows" })).toHaveText(
    "1 app that Hallkeep knows",
  );
  await find(page).press("Enter");
  await expect(title(page)).toHaveText("Add Immich");
  await expect(page.getByText(/^Filled in for you: the name Immich, the way back to /)).toBeVisible();

  // Nothing given: said at the field, with where to find it.
  await page.getByRole("button", { name: "Add Immich" }).click();
  await expect(page.getByLabel("Immich's address")).toBeFocused();
  await expect(page.getByText("Immich's address is not given.")).toBeVisible();

  await page.getByRole("button", { name: "Choose another app" }).click();
  await find(page).fill("grafana");
  await rows(page).getByRole("button", { name: /Grafana/ }).click();
  await page.getByLabel("Grafana's address").fill("metrics.example.com");
  // The one that northwind has is called so already: the name is under Advanced, which opens.
  await page.getByRole("button", { name: "Add Grafana" }).click();
  await expect(page.getByLabel("What it is called")).toBeFocused();
  await expect(page.getByText("Another app is called this already.")).toBeVisible();
  await page.getByLabel("What it is called").fill("Metrics");
  await page.getByRole("button", { name: "Add Grafana" }).click();

  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Metrics");
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  expect(made).toMatchObject({
    launch_address: "https://metrics.example.com",
    grants: 1,
    oidc: {
      redirect_addresses: ["https://metrics.example.com/login/generic_oauth"],
      groups_in_id_token: true,
      offline_access: true,
    },
  });
  // In the order in which Grafana asks, each with its button.
  await expect(settings(page, "Grafana").getByRole("listitem").first()).toContainText("root_url");
  expect(await copy(page, "root_url")).toBe("https://metrics.example.com");
  expect(await copy(page, "client_id")).toBe(made.settings.client_id);
  const secret = await copy(page, "client_secret");
  expect(secret).toMatch(/^hk_app_/);
  expect(await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]))).not.toContain(secret);

  await page.getByRole("button", { name: "I have saved it" }).click();
  await expect(setting(page, "Grafana", "client_secret")).toContainText("is not shown again");
  await expect(page.locator("body")).not.toContainText(secret);
  expect(await copy(page, "root_url")).toBe("https://metrics.example.com");
  // Loaded again on the same visit, it still says what goes where.
  await page.reload();
  await expect(settings(page, "Grafana")).toBeVisible();
  // With its address corrected, the list would say the old one: it gives way to the usual settings.
  await ask(page, hallkeep, "PATCH", "/apps/metrics", {
    launch_address: "https://graphs.example.com",
    oidc: { redirect_addresses: ["https://graphs.example.com/login/generic_oauth"] },
  });
  await page.reload();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Metrics");
  await expect(page.locator('dl[aria-label="Issuer address"]')).toBeVisible();
  await expect(settings(page, "Grafana")).toHaveCount(0);
});

test("Enter does nothing on an app that cannot be added, nor before the list has come", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  let come = () => {};
  const held = new Promise<void>((resolve) => {
    come = resolve;
  });
  await page.route("**/api/v1/organizations/*/templates", async (route) => {
    await held;
    await route.continue();
  });
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("grafana");
  await find(page).press("Enter");
  await expect(title(page)).toHaveText("Add an app");
  await expect(page).toHaveURL(`${home}/apps?open=new-app`);
  come();
  // One that Hallkeep cannot connect, and one that has no form here.
  for (const name of ["Microsoft 365", "Slack"]) {
    await find(page).fill(name);
    await expect(rows(page)).toHaveCount(2);
    await find(page).press("Enter");
    await expect(page).toHaveURL(`${home}/apps?open=new-app`);
    await expect(rows(page).filter({ hasText: name }).getByRole("button")).toHaveCount(0);
  }
});

test("a name that no template has is kept for the app of any kind", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("Status page");
  await expect(page.getByText("Hallkeep does not know an app of this name.")).toBeVisible();
  await find(page).press("Enter");
  await expect(page.getByLabel("What is it called?")).toHaveValue("Status page");
});

test("what a template fills in can be changed under Advanced", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.immich`);
  await page.getByLabel("Immich's address").fill("https://photos.example.com");
  const advanced = page.locator("details.advanced");
  await expect(advanced).toContainText("all as usual");
  await advanced.locator("summary").click();
  await expect(page.getByLabel("Send people back to")).toHaveAccessibleDescription(
    /https:\/\/photos\.example\.com\/auth\/login/,
  );
  await page.getByLabel("Send people back to").fill("https://photos.example.com/back");
  await expect(advanced).toContainText("1 not the usual");
  const groups = page.getByLabel("names groups and roles in the ID token");
  const usual = await groups.isChecked();
  await groups.click();
  await expect(advanced).toContainText("2 not the usual");
  await page.getByRole("button", { name: "Add Immich" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Immich");
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/immich");
  expect(made.oidc.redirect_addresses).toEqual(["https://photos.example.com/back"]);
  expect(made.oidc.groups_in_id_token).toBe(!usual);
});

test("picking an app fits a phone and a desk, light and dark, and works by keyboard alone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const see = async (name: string) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, `pick-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  };
  await page.goto(`${home}/apps?open=new-app`);
  await expect(find(page)).toBeVisible();
  await see("list");
  await byKeyboard(page, "the list of apps", "main");

  await find(page).focus();
  await page.keyboard.type("gitea");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Add Gitea");
  await see("form");
  await page.getByLabel("Gitea's address").focus();
  await page.keyboard.type("git.example.com");
  await page.keyboard.press("Enter");
  await expect(settings(page, "Gitea")).toBeVisible();
  await see("put");
  await byKeyboard(page, "what to put where", "main");
});

for (const [lost, path] of [
  ["the answer to adding it", "apps"],
  ["the answer to letting somebody in", "access"],
] as const)
  test(`the client secret is seen after ${lost} was lost`, async ({ hallkeep, device: _, page }) => {
    const { home } = await northwind(hallkeep, page);
    await page.goto(`${home}/apps?open=new-app.immich`);
    await page.getByLabel("Immich's address").fill("https://photos.example.com");
    let sent = 0;
    await page.route(`**/api/v1/organizations/*/${path}`, async (route) => {
      if (route.request().method() !== "POST" || sent++ > 0) return route.continue();
      await route.fetch();
      await route.abort();
    });
    await page.getByRole("button", { name: "Add Immich" }).click();
    await expect(page.getByText("Hallkeep did not answer")).toBeVisible();
    await page.getByRole("button", { name: "Add Immich" }).click();
    await expect(title(page)).toHaveText("Immich");
    await expect(settings(page, "Immich")).toBeVisible();
    // After the first of the two nobody has it any more, and another one is made.
    if (path === "apps") {
      await page.getByRole("button", { name: "Make a new one" }).click();
      await page.getByRole("button", { name: "Yes, make a new secret" }).click();
    }
    await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
    await expect(beside(page).getByText(/^hk_app_[\w-]{20,}$/)).toBeVisible();
  });
