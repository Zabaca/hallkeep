// An admin wrote another address for somebody. They are asked on the way into an app whether it is theirs, and
// get there whatever they say.

import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { held, northwind, title } from "./console.ts";
import { expect, Hallkeep, test } from "./hallkeep.ts";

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

/** On a phone and on a desk, light and dark. */
async function plainToRead(page: Page, name: string) {
  for (const colorScheme of ["dark", "light"] as const) {
    await page.emulateMedia({ colorScheme });
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await held(page, name, `${width}-${colorScheme}`, true);
    }
  }
}

/** An app that Robin may open, and another address written for them. */
async function kimIsWritten(hallkeep: Hallkeep, page: Page): Promise<App> {
  await northwind(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "notes");
  hallkeep.run("access", "grant", "--app", "notes", "--person", "robin@example.com");
  await write(hallkeep, page, KIM);
  return app;
}

/** On the page that asks, they have a code sent to the address and type it, which gets them into the app. */
async function typesTheCode(hallkeep: Hallkeep, page: Page) {
  await page.getByRole("button", { name: "Send a code to it" }).press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(KIM));
  await page.keyboard.press("Enter");
  await expect(page.getByText("Hello Robin Vega")).toBeVisible();
}

test("a changed address costs a code on the way into an app", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await kimIsWritten(hallkeep, page);
  const question = page.getByRole("heading", { level: 1, name: "Is this address yours?" });

  await page.goto(app.address);
  await expect(question).toBeVisible();
  await expect(page.locator("main")).toContainText(KIM);
  await expect(page.locator("main")).toContainText(
    "Northwind Dental shows it as yours, and Wiki asks for it.",
  );
  await plainToRead(page, "address-code");
  await page.getByRole("button", { name: "Not now" }).click();
  await expect(page.getByText("Hello Robin Vega")).toBeVisible();
  expect(app.told).not.toHaveProperty("email");
  // Not at each opening. At another sign-in they are asked again.
  await page.goto(app.address);
  await expect(page.getByText("Hello Robin Vega")).toBeVisible();
  await hallkeep.database`UPDATE sessions SET address_left_out = '{}'`;

  // With the keyboard alone, and past a sign-in that is too old to say so.
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
  await page.goto(app.address);
  await plainToRead(page, "address-again");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Sign in again" })).toBeFocused();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(question).toBeVisible();
  await typesTheCode(hallkeep, page);
  expect(app.told).toMatchObject({ email: KIM, email_verified: true });
});

test("an address that somebody has shown to be theirs takes a press", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await kimIsWritten(hallkeep, page);
  await page.goto(app.address);
  await typesTheCode(hallkeep, page);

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
  await expect(page.getByText("Hello Robin Vega")).toBeVisible();
  expect(app.told).toMatchObject({ email: KIM, email_verified: true });
  await page.goto(`${hallkeep.address}/apps`);
  await expect(title(page)).toBeVisible();
  await expect(page.getByRole("link", { name: "Is it yours?" })).toHaveCount(0);
});

test("without a mail server they are asked as well, and go on", async ({ device: _, page }) => {
  const hallkeep = await Hallkeep.start({
    HALLKEEP_MAIL_HOST: undefined,
    HALLKEEP_MAIL_PORT: undefined,
    HALLKEEP_MAIL_SECURITY: undefined,
    HALLKEEP_MAIL_SENDER: undefined,
  });
  try {
    await northwind(hallkeep, page);
    hallkeep.manage();
    const app = await App.add(hallkeep, "notes");
    hallkeep.run("access", "grant", "--app", "notes", "--person", "robin@example.com");
    await write(hallkeep, page, KIM);
    await page.goto(app.address);
    await expect(page.locator("main")).toContainText(
      "Ask whoever runs it to vouch that the address is yours",
    );
    await plainToRead(page, "address-no-mail");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Go on without it" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByText("Hello Robin Vega")).toBeVisible();
    expect(app.told).not.toHaveProperty("email");
    // Whoever writes the next address learns nothing from what the app is answered then.
    await hallkeep.database`INSERT INTO person_emails (id, person_id, address, verified_at)
      SELECT gen_random_uuid(), id, 'elsewhere@example.com', now() FROM people WHERE name = 'Robin Vega'`;
    for (const address of ["elsewhere@example.com", "nobody@example.com"]) {
      await write(hallkeep, page, address);
      await page.goto(app.address);
      await expect(page.getByText("Hello Robin Vega")).toBeVisible();
      expect(app.told).not.toHaveProperty("email");
    }
  } finally {
    await hallkeep.stop();
  }
});
