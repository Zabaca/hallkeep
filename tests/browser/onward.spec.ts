// Whoever signs in with a form, and not with a passkey, comes to the app that they were going to. Browsers
// hold the page's policy against every address that the answer to a form leads to, so only one can tell.

import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { held, northwind } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";

const press = (page: Page, name: string) => page.getByRole("button", { name }).click();
const hello = (page: Page) => page.getByText("Hello Robin Vega, on the first page.");

/** An app that Robin may open, in an organization that takes these. */
async function appThatTakes(hallkeep: Hallkeep, page: Page, rules: string): Promise<App> {
  await northwind(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "notes");
  hallkeep.run("access", "grant", "--app", "notes", "--person", ROBIN);
  hallkeep.run("vouch", ROBIN, "--yes");
  await hallkeep.database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
  return app;
}

/** In a browser that knows nothing of them. */
async function signInAgain(page: Page, app: App) {
  await page.context().clearCookies();
  await page.goto(app.address);
  const more = page.getByText("Another way", { exact: true });
  const way = page.getByRole("link", { name: "Use your password" });
  await expect(more.or(way).first()).toBeVisible();
  if (!(await way.isVisible())) await more.click();
  await way.click();
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill(PASSWORD);
  await page.keyboard.press("Enter");
}

test("a password leads on to the app, also where it is set on the way", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await appThatTakes(hallkeep, page, '{"methods": ["password"], "second_step": false}');
  await page.goto(app.address);
  await page.getByRole("link", { name: "Set a password" }).click();
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press(page, "Set it");
  await expect(hello(page)).toBeVisible();

  await signInAgain(page, app);
  await expect(hello(page)).toBeVisible();
});

test("a second step leads on to the app, also where it is set up on the way", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await appThatTakes(hallkeep, page, '{"methods": ["password"], "second_step": true}');
  await page.goto(app.address);
  await page.getByRole("link", { name: "Set a password" }).click();
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press(page, "Set it");
  await page.getByRole("link", { name: "Set up a second step" }).click();
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await page.getByLabel("The six digits it shows now").fill(digitsOf(key));
  await press(page, "Turn it on");
  await page.getByRole("link", { name: "I have written them down" }).click();
  await expect(hello(page)).toBeVisible();

  await signInAgain(page, app);
  await page.getByLabel("The six digits").fill(digitsOf(key, 1));
  await page.keyboard.press("Enter");
  await expect(hello(page)).toBeVisible();
});

test("a code by mail leads on to the app", async ({ hallkeep, device: _, page }) => {
  const rules = '{"methods": ["email_code"], "second_step": false}';
  const app = await appThatTakes(hallkeep, page, rules);
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByText("Another way", { exact: true }).click();
  await page.getByRole("link", { name: "Get a code by email" }).click();
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.keyboard.press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(ROBIN));
  await page.keyboard.press("Enter");
  await expect(hello(page)).toBeVisible();
});

test("the page in between says where it goes, for whoever stays on it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await appThatTakes(hallkeep, page, '{"methods": ["password"], "second_step": false}');
  await page.goto(app.address);
  await page.getByRole("link", { name: "Set a password" }).click();
  await page.getByLabel("Your new password").fill(PASSWORD);
  // As in a browser that lets no page go on by itself.
  await page.route("**/ways-in/password?*", (route) => route.fallback());
  await page.route("**/ways-in/password", async (route) => {
    const answer = await route.fetch({ maxRedirects: 0 });
    const body = (await answer.text()).replace(/<meta http-equiv="refresh"[^>]*>/, "");
    await route.fulfill({ response: answer, body });
  });
  await press(page, "Set it");
  await expect(page.getByRole("heading", { level: 1, name: "You go on to Wiki" })).toBeVisible();
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await held(page, "going-on", `${width}`, true);
  }
  await page.getByRole("link", { name: "Go on to Wiki" }).click();
  await expect(hello(page)).toBeVisible();
});
