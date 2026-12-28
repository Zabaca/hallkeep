// A page gives the cursor to nobody who has begun to type. Safari sets the attribute autofocus only once
// the styles are there, and a password that is being typed would go on in the field of the address, where
// everybody can read it.

import type { Page } from "@playwright/test";
import { expect, setUp, test } from "../hallkeep.ts";

const PASSWORD = "seven green boats";

const fieldsOf = (page: Page) => ({
  address: page.getByLabel("Your email address"),
  password: page.getByLabel("Your password"),
});

test("what somebody types stays in its field while the styles are on their way", async ({
  hallkeep,
  page,
  browser,
}) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  for (const javaScriptEnabled of [true, false]) {
    const context = await browser.newContext({ javaScriptEnabled });
    const theirs = await context.newPage();
    await theirs.route("**/styles/pages.css", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 600));
      await route.continue();
    });
    await theirs.goto(`${hallkeep.address}/sign-in/password`, { waitUntil: "commit" });
    const { address, password } = fieldsOf(theirs);
    await password.focus();
    await theirs.keyboard.type(PASSWORD, { delay: 60 });
    await expect(address).toHaveValue("");
    await expect(password).toHaveValue(PASSWORD);
    await context.close();
  }
});

test("whoever has not begun finds the cursor in the field that comes first", async ({
  hallkeep,
  page,
  browser,
}) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  const context = await browser.newContext();
  const theirs = await context.newPage();
  await theirs.goto(`${hallkeep.address}/sign-in/password`);
  const { address, password } = fieldsOf(theirs);
  await expect(address).toBeFocused();
  await theirs.keyboard.type("robin@example.com");
  await password.fill("eight red kites here");
  await theirs.keyboard.press("Enter");
  // Their address stands there again, so only the password is missing.
  await expect(theirs.getByRole("alert")).toBeVisible();
  await expect(address).toHaveValue("robin@example.com");
  await expect(password).toBeFocused();
  await context.close();
});

test("an answer leaves whoever types in the field that they are in", async ({ hallkeep, page }) => {
  await page.context().credentials.install();
  await page.goto(await hallkeep.setupLink());
  const [name, address] = [page.getByLabel("Your name"), page.getByLabel("Your email address")];
  await page.getByLabel("Your organization's name").fill("Northwind Dental");
  await name.fill("Robin");
  await address.fill("robin");
  let answer = () => {};
  const held = new Promise<void>((done) => {
    answer = done;
  });
  await page.route("**/setup/*/start", async (route) => {
    await held;
    await route.continue();
  });
  const button = page.getByRole("button", { name: "Make your passkey" });
  await button.press("Enter");
  await name.focus();
  await name.evaluate((field: HTMLInputElement) => field.setSelectionRange(5, 5));
  await page.keyboard.type(" Oa");
  answer();
  await expect(address).toHaveAttribute("aria-invalid", "true");
  await page.keyboard.type("kes");
  await expect(name).toHaveValue("Robin Oakes");
  await expect(address).toHaveValue("robin");
  // They are told all the same, and whoever waits is led there.
  await expect(page.getByRole("alert")).toContainText("Write the whole address");
  await button.press("Enter");
  await expect(address).toBeFocused();
});

test("an address that is refused has the cursor, and is told", async ({ hallkeep, page }) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/sign-in/password`);
  const { address, password } = fieldsOf(page);
  // As a browser does that looks at no address itself.
  await page.locator("form").evaluate((form: HTMLFormElement) => {
    form.noValidate = true;
  });
  await address.fill("robin");
  await password.fill(PASSWORD);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("Write the whole address");
  await expect(address).toBeFocused();
  await expect(address).toHaveValue("robin");
});
