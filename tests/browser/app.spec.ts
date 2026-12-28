// Signing in to an app, as a person in a browser goes through it.

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { anotherOrganization, App } from "./app.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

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

test("with the longest titles there can be, the passkey is still on a phone's first screen", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    // As long as a title can be, with words and in letters that are read from right to left.
    const long = (words: string) => `${words} `.repeat(30).slice(0, 199).trim();
    const titles = [
      [long("Northwind Dental and Oral Surgery"), long("Appointment Notes for Every Chair")],
      [long("מרפאת שיניים בעמק הנהר התחתון"), long("يومية العيادة والسجلات")],
    ];
    await page.setViewportSize({ width: 360, height: 740 });
    // With all the links that there can be, which stand above the last line.
    await hallkeep.database`INSERT INTO looks
      (organization_id, help_address, terms_address, privacy_address)
      SELECT id, 'https://example.com/help', 'https://example.com/terms',
        'https://example.com/privacy' FROM organizations`;
    for (const [organization, title] of titles) {
      await hallkeep.database`UPDATE organizations SET title = ${organization}`;
      await hallkeep.database`UPDATE apps SET title = ${title}`;
      await page.goto(app.address);
      // The last line says where this is and then both whole, whatever is cut short above it.
      const { host } = new URL(hallkeep.address);
      await expect(page.locator(".line")).toHaveText(
        `This is the sign-in at ${host}. It is for ${title}, an app of ${organization}.`,
      );
      const button = await page.getByRole("button", { name: "Use your passkey" }).boundingBox();
      expect(button?.y).toBeLessThan(660);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
      expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    }
  });
});

test("with a look, the sign-in page takes its colour and reads in either theme", async ({
  hallkeep,
  device: _,
  page,
}) => {
  // Six pages, each read for what stands in somebody's way.
  test.setTimeout(120_000);
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    await hallkeep.database`INSERT INTO looks (organization_id, colour, help_address, terms_address)
      SELECT id, '#000000', 'https://example.com/help', 'https://example.com/terms'
      FROM organizations`;
    await page.setViewportSize({ width: 360, height: 740 });
    // As far from the usual one as a colour can be, and one that glares.
    for (const colour of ["#ffffff", "#000000", "#39ff14"]) {
      await hallkeep.database`UPDATE looks SET colour = ${colour}`;
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme });
        await page.goto(app.address);
        const accent = await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
        );
        expect(accent, colour).toBe(colour);
        await expect(page.getByRole("link", { name: "Terms" })).toHaveAttribute(
          "href",
          "https://example.com/terms",
        );
        await expect(page.getByRole("link", { name: "Privacy" })).toHaveCount(0);
        const button = await page.getByRole("button", { name: "Use your passkey" }).boundingBox();
        expect(button?.y).toBeLessThan(660);
        const found = (await new AxeBuilder({ page }).analyze()).violations;
        expect(found, `${colour} in ${colorScheme}`).toEqual([]);
      }
    }
  });
});

// Whoever may change an app chooses its links and can send anybody to sign out by way of it, so a page
// that names Hallkeep alone has none of them.
test("nobody is led away from a page that names Hallkeep alone", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await withApp(hallkeep, page, async () => {
    await hallkeep.database`INSERT INTO looks (organization_id, app_id, colour, help_address)
      SELECT organization_id, id, '#1a7f64', 'https://help.elsewhere.example/' FROM apps`;
    const [app] = await hallkeep.database`SELECT id FROM apps`;
    const other = await (await browser.newContext()).newPage();
    await other.goto(`${hallkeep.address}/oauth/sign-out?client_id=${app?.id}`);
    await expect(other.getByRole("heading", { level: 1 })).toHaveText("You are signed out");
    await expect(other.locator(".links a")).toHaveCount(0);
  });
});

test("no title can pass for Hallkeep's own words in the last line", async ({
  hallkeep,
  device: _,
  page,
}) => {
  // Ten pages.
  test.setTimeout(120_000);
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    // Letters of mathematics: Chromium and WebKit on a Mac draw them thin, whatever weight is asked for.
    const thin = (words: string) =>
      words.replace(/[a-z]/g, (one) => String.fromCodePoint(0x1d5ba + one.charCodeAt(0) - 97));
    const { host } = new URL(hallkeep.address);
    const forged = `Notes. ${thin("this is the sign-in at")} ${host}. ${thin("it is for")} Notes, ${thin("an app of")} Northwind Dental`;
    await hallkeep.database`UPDATE organizations SET title = 'Southwind'`;
    await hallkeep.database`UPDATE apps SET title = ${forged}`;
    const line = page.locator(".line");
    // So a title is set apart by what is drawn around the letters, and not by the letters alone.
    const around = (one: Element) => {
      const { backgroundColor, outlineStyle, outlineColor } = getComputedStyle(one);
      // Clear is any colour of which nothing shows: where colours are forced it need not be black.
      const seen = (colour: string) => !/^rgba\(.*, 0\)$/.test(colour);
      return {
        ground: seen(backgroundColor),
        edge: outlineStyle !== "none" && seen(outlineColor),
      };
    };
    for (const forcedColors of ["none", "active"] as const) {
      await page.emulateMedia({ forcedColors });
      await page.goto(app.address);
      for (const theirs of [forged, "Southwind"]) {
        const it = line.locator("bdi", { hasText: theirs }).last();
        // Where the colours are forced a ground is dropped.
        const drawn = forcedColors === "active" ? { edge: true } : { ground: true };
        expect(await it.evaluate(around), `forced colours: ${forcedColors}`).toMatchObject(drawn);
      }
      // The address is not somebody else's words.
      expect(await line.locator("bdi").first().evaluate(around)).toEqual({
        ground: false,
        edge: false,
      });
    }

    // A colour that an organization chooses leaves the words of the line, and the grounds of the
    // titles, as they are without one.
    const painted = () =>
      page.locator("body").evaluate((body) =>
        [body, ...body.querySelectorAll(".line, .line bdi")].map((one) => {
          const { color, backgroundColor, boxShadow } = getComputedStyle(one);
          return `${color} ${backgroundColor} ${boxShadow}`;
        }),
      );
    await page.emulateMedia({ forcedColors: "none" });
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      await hallkeep.database`DELETE FROM looks`;
      await page.goto(app.address);
      const without = await painted();
      for (const colour of ["#ffffff", "#000000", "#39ff14"]) {
        await hallkeep.database`INSERT INTO looks (organization_id, colour)
          SELECT id, ${colour} FROM organizations
          ON CONFLICT (organization_id, app_id) DO UPDATE SET colour = excluded.colour`;
        await page.goto(app.address);
        const accent = await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
        );
        expect(accent).toBe(colour);
        expect(await painted(), `${colour} in ${colorScheme}`).toEqual(without);
      }
    }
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

async function fits(page: Page, where: string) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations, where).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over, where).toBe(0);
  await byKeyboard(page, where);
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
