import type { Page } from "@playwright/test";
import { beside, held, northwind, pictures, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

/** With SHOTS=1, what is on the screen now at both widths, light and dark, held to the rules. */
async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1440, height: 900 };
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
  await page.setViewportSize(was);
}

test("the settings say what is not the usual, and what a change does", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings`);
  await expect(title(page)).toHaveText("Everything here is as usual");
  const list = page.getByRole("list", { name: "Settings" });
  await expect(list.getByRole("button")).toHaveCount(5);
  await expect(list).toContainText("With a passkey or a password, and a second step");
  await shown(page, "walk-settings");

  // Nobody shuts themselves out: whoever signed in with a passkey cannot take passkeys away.
  await list.getByRole("button", { name: /How people sign in/ }).click();
  await page.getByRole("checkbox", { name: /A passkey/ }).uncheck();
  await expect(beside(page)).toContainText("Signing in with a passkey no longer counts.");
  await expect(beside(page)).toContainText("It counts at once");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("You would shut yourself out. Nothing was changed.");
  await shown(page, "walk-refused");
  await page.getByRole("checkbox", { name: /A passkey/ }).check();
  await page.getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect(beside(page)).toContainText("People can also sign in with a code by mail.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(title(page).first()).toHaveText("1 setting is not the usual");

  await list.getByRole("button", { name: /How long a sign-in lasts/ }).click();
  await page.getByLabel("Sign in again after at most").fill("1");
  await expect(beside(page)).toContainText("whoever signed in more than 24 hours ago");
  await shown(page, "walk-lasting");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("24 hours at most, 24 hours away");
  await expect(title(page).first()).toHaveText("2 settings are not the usual");

  await list.getByRole("button", { name: /Mail/ }).click();
  await page.getByLabel("Which mail server?").fill("localhost");
  await page.getByLabel("Which address do letters come from?").fill("login@example.com");
  await page.getByLabel("What does it know Hallkeep by?").fill("hallkeep");
  await page.getByLabel("Password of that login").fill("a password for the mail server");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Through your mail server, localhost");
  // The password was sent once and is kept nowhere.
  await expect(page.getByLabel("Password of that login")).toHaveValue("");
  const kept = await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));
  expect(kept).not.toContain("a password for the mail server");
  await page.getByLabel("Send it to").fill("robin@example.com");
  await page.getByRole("button", { name: "Send a test letter" }).click();
  await expect(beside(page)).toContainText("The letter was not sent.");
  await shown(page, "walk-mail");

  await list.getByRole("button", { name: /The audit log/ }).click();
  await page.getByLabel("Days that an entry is kept").fill("90");
  await expect(beside(page)).toContainText("Entries older than 90 days are removed");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("Tick the box first");
  await page.getByRole("checkbox", { name: /Remove what is older than 90 days/ }).check();
  await shown(page, "walk-log-kept");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Entries are kept 90 days");

  await list.getByRole("button", { name: /The name/ }).click();
  await page.getByLabel("What people call it").fill("Northwind Dental Care");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Northwind Dental Care · northwind-dental");
});

pictures(async ({ look }) => {
  await look("settings", "/settings");
  await look("settings-signin", "/settings?open=setting.signin");
  await look("settings-mail", "/settings?open=setting.mail");
});
