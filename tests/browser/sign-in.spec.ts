import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, setUp, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";
import { tour } from "./tour.ts";

test("from an empty database to signed in, out and in again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.goto(hallkeep.address);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Hallkeep is not set up yet");

  await page.goto(await hallkeep.setupLink());
  await expect(page.getByText("This address is permanent.")).toBeVisible();
  await expect(page.getByText(hallkeep.address)).toBeVisible();
  await setUp(hallkeep, page);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No apps are open to you yet");
  await expect(page.getByText("Robin Vega, owner of Northwind Dental")).toBeVisible();

  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
  await page.goto(`${hallkeep.address}/apps`);
  await expect(page).toHaveURL(`${hallkeep.address}/sign-in`);

  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  await page.goto(`${hallkeep.address}/apps`);
  await expect(page.getByText("Robin Vega, owner of Northwind Dental")).toBeVisible();

  await page.goto(await hallkeep.setupLink());
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("There is no page here");
});

test("setup with the keyboard alone, with its mistakes read out", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.goto(await hallkeep.setupLink());
  await page.keyboard.press("Tab");
  const organization = page.getByLabel("Your organization's name");
  await expect(organization).toBeFocused();
  await page.keyboard.type("Northwind Dental");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.type("robin");
  await page.keyboard.press("Enter");

  // The first field that is wrong has the focus, and each says what is wrong with it.
  const name = page.getByLabel("Your name");
  const address = page.getByLabel("Your email address");
  await expect(name).toBeFocused();
  await expect(name).toHaveAttribute("aria-invalid", "true");
  await expect(name).toHaveAccessibleDescription("Fill this in.");
  await expect(address).toHaveAccessibleDescription(/Write the whole address/);
  await expect(organization).not.toHaveAttribute("aria-invalid");
  await expect(organization).toHaveValue("Northwind Dental");

  await page.keyboard.type("Robin Vega");
  await page.keyboard.press("Tab");
  await page.keyboard.type("robin@example.com");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Make your passkey" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("what goes wrong with a passkey is said, and can be tried again", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.getByRole("button", { name: "Sign out" }).click();
  const button = page.getByRole("button", { name: "Use your passkey" });
  const trouble = page.getByRole("alert");

  await device.recognises(false);
  await button.click();
  await expect(trouble).toContainText("No passkey was used");
  await expect(trouble).toBeFocused();

  await device.recognises(true);
  await hallkeep.database`UPDATE people SET disabled_at = now()`;
  await button.click();
  await expect(trouble).toContainText("Your sign-in is turned off");
  const number = (await trouble.innerText()).match(/number: (\S+)\./)?.[1] ?? "";
  const [entry] = await hallkeep.database`
    SELECT details ->> 'why' AS why FROM audit_log WHERE reference = ${number}`;
  expect(entry?.why).toBe("person_disabled");

  await hallkeep.database`UPDATE people SET disabled_at = NULL`;
  await button.click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("an owner who lost their passkey makes a new one, and then another", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.getByRole("button", { name: "Sign out" }).click();
  await device.forgetAll();

  await page.goto(hallkeep.recoveryLink());
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(
    "Make a new passkey, Robin Vega",
  );
  await page.getByRole("radio", { name: /^Keep it/ }).check();
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  await page.goto(`${hallkeep.address}/apps`);

  // The same device is told that it has one already.
  await page.getByRole("link", { name: "How you sign in" }).click();
  await page.getByRole("link", { name: "Add a passkey" }).click();
  await page.getByLabel("What to call it").fill("Phone");
  await page.getByRole("button", { name: "Make a passkey" }).click();
  await expect(page.getByRole("alert")).toContainText("This device already has a passkey for you");
  await device.forgetAll();
  await page.getByRole("button", { name: "Make a passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/ways-in?said=passkey-added`);
  const [found] = await hallkeep.database`
    SELECT string_agg(name, ', ' ORDER BY id) AS names FROM passkeys`;
  expect(found?.names).toBe("First passkey, Passkey made in recovery, Phone");
});

test("a name typed for a passkey comes back after the sign-in that it needs", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/passkeys/new`);
  await page.getByLabel("What to call it").fill("Phone");
  // The sign-in grows old while they are on the page.
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
  await page.getByRole("button", { name: "Make a passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/sign-in?then=passkey`);
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/passkeys/new`);
  await expect(page.getByLabel("What to call it")).toHaveValue("Phone");
  await device.forgetAll();
  await page.getByRole("button", { name: "Make a passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/ways-in?said=passkey-added`);
});

test("at another address than its own, the page says where to go", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address.replace("localhost", "127.0.0.1")}/sign-in`);
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page.getByRole("alert")).toContainText(`Open ${hallkeep.address} instead.`);
});

/** What a person who cannot see, or has a small screen, would run into. */
async function fits(page: Page, where: string) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations, where).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over, where).toBe(0);
  await byKeyboard(page, where);
}

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`every page at ${width} px in ${colorScheme}`, async ({ hallkeep, device, page }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await page.goto(hallkeep.address);
      await fits(page, "not set up");
      await page.goto(await hallkeep.setupLink());
      await fits(page, "setup");
      await page.getByRole("button").click();
      await expect(page.getByText("Fill this in.")).toHaveCount(3);
      await fits(page, "setup with mistakes");
      await setUp(hallkeep, page);
      await fits(page, "no apps");
      await page.goto(`${hallkeep.address}/passkeys/new`);
      await fits(page, "another passkey");
      await page.goto(hallkeep.recoveryLink());
      await fits(page, "recovery");
      await page.goto(`${hallkeep.address}/none`);
      await fits(page, "no page");
      await page.goto(`${hallkeep.address}/apps`);
      await page.getByRole("button", { name: "Sign out" }).click();
      await page.getByText("Another way").click();
      await fits(page, "sign in");
      await device.recognises(false);
      await page.getByRole("button", { name: "Use your passkey" }).click();
      await expect(page.getByRole("alert")).toBeVisible();
      await fits(page, "sign in with trouble");
    });

    test(`every page of the other ways in at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      test.slow();
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await setUp(hallkeep, page);
      await tour(hallkeep, page, (name) => fits(page, name));
    });
  }
}
