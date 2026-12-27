// Signing in to an app, as a person in a browser goes through it.

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

const access = ["--app", "wiki", "--person", "robin@example.com"];

async function withApp(hallkeep: Hallkeep, page: Page, check: (app: App) => Promise<void>) {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  try {
    await check(app);
  } finally {
    app.stop();
  }
}

test("an app signs someone in, and later without a word", async ({ hallkeep, device: _, page }) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    await page.getByRole("button", { name: "Sign out" }).click();
    await page.goto(app.address);
    await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/sign-in\\?request=`));
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
    await page.goto(`${app.address}/?page=second`);
    await expect(page.getByText("Hello Robin Vega, on the second page.")).toBeVisible();
  });
});

test("tabs opened at once each end where they were going", async ({
  hallkeep,
  device,
  page,
  context,
}) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    // As when a browser that knows nothing of Hallkeep opens the tabs of last time.
    await context.clearCookies();
    const other = await context.newPage();
    await Promise.all([
      page.goto(`${app.address}/?page=first`),
      other.goto(`${app.address}/?page=second`),
    ]);
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
    await device.giveAll(await Device.in(context, other));
    await other.getByRole("button", { name: "Use your passkey" }).click();
    await expect(other.getByText("Hello Robin Vega, on the second page.")).toBeVisible();
    const left = (await context.cookies()).filter(({ name }) => name.includes("hk_browser_"));
    expect(left).toEqual([]);
  });
});

test("someone without access is told so, and gets in once they have it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    await page.goto(app.address);
    await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/no-access\\?request=`));
    await expect(page.getByText("Robin Vega").first()).toBeVisible();
    hallkeep.run("access", "grant", ...access);
    await page.reload();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
  });
});

test("signing out in an app signs out of Hallkeep, and asks when the app does not say who", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    await page.goto(app.address);
    await page.goto(await app.signOut(true));
    await expect(page.getByText("Bye.")).toBeVisible();

    await page.goto(app.address);
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega")).toBeVisible();
    await page.goto(await app.signOut(false));
    await page.getByRole("link", { name: "No, stay signed in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await page.goto(await app.signOut(false));
    await page.getByRole("button", { name: "Yes, sign me out" }).click();
    await page.getByRole("link", { name: "Go back to Wiki" }).click();
    await expect(page.getByText("Bye.")).toBeVisible();
    await page.goto(`${hallkeep.address}/apps`);
    await expect(page.getByRole("button", { name: "Use your passkey" })).toBeVisible();
  });
});

/** Another organization that the same person belongs to, and through which the app is open too. */
async function anotherOrganization({ database: db }: Hallkeep) {
  const id = crypto.randomUUID();
  await db`INSERT INTO organizations (id, name, title) VALUES (${id}, 'southwind', 'Southwind')`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address)
    SELECT gen_random_uuid(), ${id}, id, name, 'robin@example.com' FROM people`;
  await db`INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
    SELECT organization_id, id, ${id} FROM apps`;
  await db`INSERT INTO access (id, organization_id, app_id, membership_id)
    SELECT gen_random_uuid(), ${id}, a.id, m.id FROM apps a, memberships m
    WHERE m.organization_id = ${id}`;
}

async function fits(page: Page, where: string) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations, where).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over, where).toBe(0);
  if (process.env.SHOTS === undefined) return;
  const { width } = page.viewportSize() ?? { width: 0 };
  const dark = await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches);
  const name = where.replaceAll(" ", "-");
  await page.screenshot({
    path: `shots/${name}-${width}-${dark ? "dark" : "light"}.png`,
    fullPage: true,
  });
}

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`the pages on the way to an app at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await withApp(hallkeep, page, async (app) => {
        const asks = `${hallkeep.address}/oauth/authorize`;
        await page.goto(`${asks}?client_id=none`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Hallkeep does not know this app",
        );
        await fits(page, "app unknown");
        const [{ client_id }] = await hallkeep.database`SELECT client_id FROM oidc_connections`;
        await page.goto(`${asks}?client_id=${client_id}&redirect_uri=https://example.com/`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "This app cannot sign you in yet",
        );
        await expect(page.getByText("example.com")).toHaveCount(0);
        await fits(page, "app address");
        await page.goto(`${hallkeep.address}/oauth/continue?request=none`);
        await fits(page, "request over");
        const tries = `${hallkeep.address}/oauth/try?client_id=${client_id}`;
        await page.goto(tries);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Wiki does not open for you yet",
        );
        await fits(page, "trial");
        await page.goto(`${tries}&redirect_uri=${encodeURIComponent(`${app.address}/Callback/`)}`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Wiki is not set up right yet",
        );
        await fits(page, "trial of a wrong address");

        await page.goto(app.address);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "You do not have access to Wiki",
        );
        await fits(page, "no access");

        hallkeep.run("access", "grant", ...access);
        await page.goto(`${hallkeep.address}/apps`);
        await expect(page.getByText("Wiki", { exact: true })).toBeVisible();
        await fits(page, "my apps");
        await anotherOrganization(hallkeep);
        await page.goto(app.address);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Where do you want to open Wiki?",
        );
        await fits(page, "choose");
        await page.getByRole("link", { name: "Open it in Southwind" }).click();
        await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();

        await page.goto(`${hallkeep.address}/oauth/sign-out?id_token_hint=none`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "The app could not sign you out here",
        );
        await fits(page, "sign out wrong");
        await page.goto(await app.signOut(false));
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Do you want to sign out?",
        );
        await fits(page, "sign out");
        await page.getByRole("button", { name: "Yes, sign me out" }).click();
        await expect(page.getByRole("heading", { level: 1 })).toHaveText("You are signed out");
        await fits(page, "signed out");
      });
    });
  }
}
