import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { ask, beside, held, northwind, pictures } from "./console.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

interface Made {
  launch_address: string;
  grants: number;
  oidc: { redirect_addresses: string[] };
}

test.use({ permissions: ["clipboard-read", "clipboard-write"] });

/** What a press of its Copy button puts on the clipboard. */
async function copy(page: Page, what: string): Promise<string> {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
}

/** Opens what the button says in its new tab, and gives that tab. */
async function open(page: Page, button: RegExp): Promise<Page> {
  const [tab] = await Promise.all([
    page.context().waitForEvent("page"),
    page.getByRole("link", { name: button }).click(),
  ]);
  return tab;
}

/** Adds an app as somebody would who has its address and nothing else. */
async function add(page: Page, name: string, address: string) {
  await page.getByRole("link", { name: "Add an app" }).click();
  await page.getByLabel("What is it called?").fill(name);
  await page.getByLabel("Its address").fill(address);
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(name);
}

/**
 * The first five minutes: add, copy, try, mend the address that was not known, try again, and let
 * others in. `see` looks at each stage.
 */
async function walk(
  hallkeep: Hallkeep,
  page: Page,
  see: (name: string) => Promise<unknown> = async () => {},
) {
  const app = await App.listen("/login/generic_oauth");
  const home = `${hallkeep.address}/console/northwind-dental`;
  await page.goto(home);
  await page.getByRole("link", { name: "Add an app" }).click();
  await page.getByLabel("What is it called?").fill("Metrics");
  await page.getByLabel("Its address").fill(app.address);
  await see("add");
  await page.getByRole("button", { name: "Add the app" }).click();

  await expect(page.getByText("Metrics is added. Now connect it.")).toBeVisible();
  await see("added");
  const client_id = await copy(page, "Client ID");
  const client_secret = await copy(page, "client secret");
  const issuer = await copy(page, "Issuer address");
  expect(issuer).toBe(hallkeep.address);
  app.use({ issuer, client_id, client_secret });
  await page.getByRole("button", { name: "I have saved it" }).click();

  // The app sends people back to a path that nobody has told Hallkeep of.
  const first = await open(page, /^Open Metrics/);
  await expect(first.getByRole("heading", { level: 1 })).toBeVisible();
  await first.close();
  await expect(page.getByText("an address that it does not have here")).toBeVisible();
  await see("wrong-address");
  await page.getByRole("button", { name: "Allow this address" }).click();
  await expect(page.getByText("Waiting for Metrics to send you to Hallkeep")).toBeVisible();

  const second = await open(page, /^Open Metrics/);
  await expect(second.getByText("Hello Robin Vega")).toBeVisible();
  await second.close();
  await expect(page.getByText("You signed in to Metrics through Hallkeep")).toBeVisible();
  await see("works");

  return app;
}

test("an app is added, its values copied, tried, its address mended, and others let in", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  const app = await walk(hallkeep, page);
  const offered = page.getByRole("list", { name: "People and groups who could be let in" });
  await offered
    .getByRole("listitem")
    .filter({ hasText: "Front desk" })
    .getByRole("button", { name: "Let in" })
    .click();
  const who = page.getByRole("list", { name: "Who can use it" });
  await expect(who.getByRole("listitem")).toHaveCount(2);
  await expect(page.getByText("4 people", { exact: true })).toBeVisible();
  // Loaded again, it says that it works and who last got in.
  await page.reload();
  await expect(page.getByText("It works.")).toBeVisible();
  await expect(page.getByText("You signed in to Metrics today at")).toBeVisible();
  await page.goto(`${home}/apps`);
  await expect(page.getByRole("button", { name: /Metrics/ })).toContainText("Front desk");
  expect(groups.size).toBe(3);
  app.stop();
});

test("the walk fits a phone and a desk, light and dark", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const app = await walk(hallkeep, page, async (name) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        // Under the bar a button counts as hidden, which it is not when somebody goes to it.
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, `walk-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  });
  app.stop();
});

pictures(async ({ look, page, hallkeep, apps }) => {
  await look("apps", "/apps");
  await look("app-never-tried", `/apps?open=app.${apps.get("wiki")}`);
  const front = await ask(page, hallkeep, "POST", "/apps", {
    name: "status",
    title: "Status page",
    oidc: { public: true },
  });
  await ask(page, hallkeep, "POST", `/apps/${front.id}/front-check`, { host: "status.example.com" });
  await look("app-front-check", `/apps?open=app.${front.id}`, () =>
    expect(page.getByText("Let nothing but the proxy reach Status page")).toBeVisible(),
  );
  await look("app-advanced", `/apps?open=app.${apps.get("grafana")}`, async () => {
    await page.getByText("Advanced").click();
  });
});

test("an app is added with three things and one press", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental`);
  await add(page, "Wiki", "wiki.example.com");
  const app = await ask<Made>(page, hallkeep, "GET", "/apps/wiki");
  expect(app).toMatchObject({
    launch_address: "https://wiki.example.com",
    grants: 1,
    oidc: { redirect_addresses: ["https://wiki.example.com"] },
  });
});
