// A browser can lose the script of a page, as when the network changes while it loads. The button for a
// passkey then sends a plain form (refusal R30).

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { Device, linkIn } from "./device.ts";
import { expect, setUp, test } from "./hallkeep.ts";

/** Opens the page without its script, presses the button, and then finds the script there again. */
async function pressWithout(
  page: Page,
  address: string,
  button: string,
  typed: [string, string][],
  chosen: RegExp[] = [],
) {
  const script = "**/scripts/passkey.js";
  await page.route(script, (route) => route.abort("connectionreset"));
  await page.goto(address);
  const heading = await page.getByRole("heading", { level: 1 }).innerText();
  for (const [label, value] of typed) await page.getByLabel(label).fill(value);
  for (const name of chosen) await page.getByRole("radio", { name }).check();
  await page.unroute(script);
  await page.getByRole("button", { name: button }).click();

  const trouble = page.getByRole("alert");
  await expect(trouble).toHaveText("A part of this page did not load. Press again.");
  await expect(trouble).toBeFocused();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(heading);
  for (const [label, value] of typed) await expect(page.getByLabel(label)).toHaveValue(value);
  for (const name of chosen) await expect(page.getByRole("radio", { name })).toBeChecked();
  expect(new URL(page.url()).search).toBe("");
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations).toEqual([]);
  await page.getByRole("button", { name: button }).click();
}

test("setup, another passkey, sign-in and recovery", async ({ hallkeep, device, page }) => {
  await pressWithout(page, await hallkeep.setupLink(), "Make your passkey", [
    ["Your organization's name", "Northwind Dental"],
    ["Your name", "Robin Vega"],
    ["Your email address", "robin@example.com"],
  ]);
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);

  await device.forgetAll();
  await pressWithout(page, `${hallkeep.address}/passkeys/new`, "Make a passkey", [
    ["What to call it", "Phone"],
  ]);
  await expect(page).toHaveURL(`${hallkeep.address}/ways-in?said=passkey-added`);

  await page.goto(`${hallkeep.address}/apps`);
  await page.getByRole("button", { name: "Sign out" }).click();
  await pressWithout(page, `${hallkeep.address}/sign-in`, "Use your passkey", []);
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);

  await device.forgetAll();
  await pressWithout(page, hallkeep.recoveryLink(), "Make your passkey", [], [/^Keep it/]);
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("an invitation, for somebody new and for someone who has no passkey", async ({
  hallkeep,
  device,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  const invite = (name: string) =>
    linkIn(hallkeep.run("organization", "create", name, "--owner", "sam@example.com"));
  const context = await browser.newContext();
  const sams = await context.newPage();
  await Device.in(context, sams);
  await pressWithout(sams, invite("Southwind"), "Make your passkey", [["Your name", "Sam Ito"]]);
  await expect(sams).toHaveURL(`${hallkeep.address}/console/southwind`);
  await context.close();

  // As someone is who came in with a password.
  await hallkeep.database`DELETE FROM passkeys`;
  await hallkeep.database`UPDATE organizations SET rules = rules || '{"methods": ["passkey", "password"]}'`;
  await device.forgetAll();
  const link = invite("Eastwind");
  await hallkeep.database`UPDATE organizations SET rules = '{}' WHERE name = 'eastwind'`;
  await pressWithout(page, link, "Make a passkey and join", []);
  await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/console`));
});
