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
