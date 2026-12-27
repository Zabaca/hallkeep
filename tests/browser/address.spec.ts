// An admin wrote another address for somebody. They are asked on the way into an app whether it is theirs, and
// get there whatever they say.

import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { held, northwind, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const KIM = "kim@example.com";

/** As the console does it. */
async function write(hallkeep: Hallkeep, page: Page, address: string) {
  const people = `${hallkeep.address}/api/v1/organizations/northwind-dental/people`;
  const { items } = await (await page.request.get(people)).json();
  const robin = items.find((one: { name: string }) => one.name.startsWith("Robin"));
  const changed = await page.request.patch(`${people}/${robin.id}`, {
    headers: { origin: hallkeep.address },
    data: { address },
  });
  expect(changed.ok(), await changed.text()).toBe(true);
}

/** On a phone and on a desk. */
async function plainToRead(page: Page, name: string) {
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await held(page, name, `${width}`, true);
  }
}

test("a changed address costs a code or a press on the way into an app", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await northwind(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "notes");
  app.asksNothing = true;
  hallkeep.run("access", "grant", "--app", "notes", "--person", "robin@example.com");
  await write(hallkeep, page, KIM);
  const question = page.getByRole("heading", { level: 1, name: `Is ${KIM} yours?` });

  await page.goto(app.address);
  await expect(question).toBeVisible();
  await expect(page.locator("main")).toContainText("Northwind Dental shows it as your address.");
  await plainToRead(page, "address-code");
  await page.getByRole("link", { name: "Not now" }).click();
  await expect(page).toHaveURL(new RegExp(`^${app.address}/callback`));
  await expect(page.locator("body")).toContainText("No address for you.");

  // With the keyboard alone, and past a sign-in that is too old to say so.
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
  await page.goto(app.address);
  await plainToRead(page, "address-again");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Sign in again" })).toBeFocused();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(question).toBeVisible();
  await page.getByRole("button", { name: "Send a code to it" }).press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(KIM));
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(new RegExp(`^${app.address}/callback`));
  await expect(page.locator("body")).toContainText(KIM);

  // Back to the one from before and to this one again: it is shown by now, so it takes a press. The page of
  // their apps leads there too.
  await write(hallkeep, page, "robin@example.com");
  await write(hallkeep, page, KIM);
  await page.goto(`${hallkeep.address}/apps`);
  await expect(page.locator("main")).toContainText(
    `Northwind Dental shows ${KIM} as your address.`,
  );
  await plainToRead(page, "address-apps");
  await page.goto(`${hallkeep.address}/ways-in`);
  await plainToRead(page, "address-ways-in");
  await page.goto(app.address);
  await plainToRead(page, "address-press");
  await page.getByRole("button", { name: "Yes, it is mine" }).click();
  await expect(page).toHaveURL(new RegExp(`^${app.address}/callback`));
  await expect(page.locator("body")).toContainText(KIM);
  await page.goto(`${hallkeep.address}/apps`);
  await expect(title(page)).toBeVisible();
  await expect(page.getByRole("link", { name: "Is it yours?" })).toHaveCount(0);
});
