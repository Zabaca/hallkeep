import type { Browser, Page } from "@playwright/test";
import { App } from "./app.ts";
import { ask, beside, held, northwind, pictures, title } from "./console.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

/** Another person at a device of their own. */
async function somebody(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  return page;
}

/** An app that everybody at the practice may open, and that renews on its own. */
async function timeClock(hallkeep: Hallkeep): Promise<App> {
  hallkeep.manage();
  const app = await App.add(hallkeep, "time-clock");
  hallkeep.run("app", "change", "time-clock", "--title", "Time clock", "--offline-access", "true");
  hallkeep.run("access", "grant", "--app", "time-clock", "--group", "everyone");
  app.scope = "openid profile email offline_access";
  return app;
}

/** With SHOTS=1, what is on the screen now at both widths, light and dark, held to the rules. */
async function shown(page: Page, name: string) {
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      // As tall as the page, or what stays at the bottom of the window covers the middle of it.
      const height = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(height, width === 360 ? 780 : 900) });
      await held(page, name, `${width}-${colorScheme}`);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 1440, height: 900 });
}

test("someone is added, joins, opens an app, and loses it when they leave", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const app = await timeClock(hallkeep);

  await page.goto(`${home}/people`);
  await expect(title(page)).toHaveText("7 people");
  await page.getByRole("button", { name: "Add someone" }).click();
  await page.getByLabel("Email address").fill("lena@example.com\nNoor Haddad <noor@example.com>");
  await page.getByRole("checkbox", { name: "Everyone at the practice" }).check();
  await shown(page, "walk-add");
  await page.getByRole("button", { name: "Send 2 invitations" }).click();
  await expect(page.getByRole("heading", { name: "Both are invited" })).toBeVisible();
  await shown(page, "walk-added");

  const lena = await somebody(browser);
  await lena.goto(await hallkeep.mailbox.invitation("lena@example.com"));
  await lena.getByLabel("Your name").fill("Lena Ortiz");
  await lena.getByLabel("Your name").press("Enter");
  await expect(lena).toHaveURL(`${hallkeep.address}/apps`);
  await lena.goto(app.address);
  await expect(lena.locator("body")).toContainText("Hello Lena Ortiz");
  expect(await app.refresh()).toBe(200);

  await page.goto(`${home}/people`);
  await expect(title(page)).toHaveText("8 people");
  await expect(page.getByText("1 invitation is still open.")).toBeVisible();
  await shown(page, "walk-list");
  await page.getByRole("button", { name: /Noor Haddad/ }).click();
  await expect(beside(page)).toContainText("A letter with the link went to noor@example.com");
  await shown(page, "walk-invitation");

  await page.getByLabel("Find by name or address").fill("lena");
  await page.getByRole("button", { name: /Lena Ortiz/ }).click();
  await expect(beside(page)).toContainText("Can open 3 apps");
  await expect(beside(page)).toContainText("The last app they opened was Time clock");
  await shown(page, "walk-person");

  await page.getByRole("button", { name: "Lena Ortiz is leaving" }).click();
  await expect(beside(page)).toContainText("Ends at once: their membership, 3 apps, 1 group");
  // The question is on the first screen.
  await expect(page.getByRole("button", { name: "Yes, end Lena Ortiz's membership" })).toBeInViewport();
  await shown(page, "walk-leaving");
  await page.getByText("Ends at once:").click();
  await expect(beside(page)).toContainText("Their access to 3 apps: Nextcloud, Time clock and Wiki.");
  await expect(beside(page)).toContainText("Their place in Everyone at the practice.");
  await page.getByRole("button", { name: "Yes, end Lena Ortiz's membership" }).click();

  const report = beside(page);
  await expect(report.getByRole("heading", { level: 1 })).toHaveText("Lena Ortiz is out");
  await expect(report).toContainText("They can no longer sign in to anything at Northwind Dental.");
  await expect(report).toContainText(/Ended today at \d\d:\d\d by you\./);
  // What they used stands open, what they never used is folded, and no app is named twice.
  await expect(report.getByRole("button", { name: /Time clock/ })).toHaveCount(1);
  await expect(report).toContainText("They last signed in today at");
  await expect(report.getByText("2 more that they could open.")).toBeVisible();
  await expect(report.getByRole("button", { name: /Nextcloud/ })).toBeHidden();
  await expect(report).toContainText("may still accept them");
  // They stay in the list beside, though they are gone from the organization.
  await expect(page.getByRole("button", { name: /Lena Ortiz/ })).toContainText("Left today");
  expect(await app.refresh()).toBe(400);
  await shown(page, "walk-left");

  // After the five minutes, nothing is said of them.
  await page.clock.install({ time: Date.now() + 6 * 60_000 });
  await page.reload();
  await expect(report).toContainText("Lena Ortiz is out");
  await expect(report).not.toContainText("may still accept them");
  app.stop();
});

pictures(async ({ look, page, hallkeep, people }) => {
  await look("person", `?open=person.${people.get("Ana Duarte")}`);
  await look("people", "/people");
  await look("new-person", "/people?open=new-person");
  await look("leaving", `/people?open=leaving.${people.get("Ana Duarte")}`);
  await ask(page, hallkeep, "DELETE", `/people/${people.get("Ana Duarte")}`);
  await look("left", `/people?open=person.${people.get("Ana Duarte")}`);
});
