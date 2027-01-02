// A secret is given once. What a form does when the answer that had it is lost.
import type { Page } from "@playwright/test";
import { expect, test, visit } from "./kit.ts";

test("a secret whose answer was lost is said to be lost, and another is offered", async ({
  page,
}) => {
  await visit(page, "parts");
  const form = page.getByRole("form", { name: "A key for an agent" });
  const name = form.getByLabel("What the key is for");
  const add = form.getByRole("button", { name: "Make the key" });
  await name.fill("lost");
  await add.click();
  await expect(form.getByText("It is not added twice.")).toBeVisible();
  await expect(name).toHaveValue("lost");
  await add.click();

  const made = page.getByRole("region", { name: "It was added" });
  await expect(made).toContainText("It was added, but its key cannot be shown");
  await expect(made).toBeFocused();
  await made.getByRole("button", { name: "Make a new key" }).click();
  await expect(made.getByText("example-second-key-for-lost")).toBeVisible();
  const kept = await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));
  expect(kept).not.toContain("example-second-key");
  await made.getByRole("button", { name: "I have saved it" }).click();
  await expect(page.getByText("example-second-key-for-lost")).toBeHidden();
});

test("a secret that came is shown once, in place of the form", async ({ page }) => {
  await visit(page, "parts");
  await page.getByLabel("What the key is for").fill("ops");
  await page.getByRole("button", { name: "Make the key" }).click();
  await expect(page.getByText("example-key-for-ops")).toBeVisible();
  await expect(page.getByRole("form", { name: "A key for an agent" })).toBeHidden();
});

test.describe("a key made beside the list", () => {
  const name = (page: Page) => page.getByLabel("What the key is for");
  const send = (page: Page) => page.getByRole("button", { name: "Make the key" });
  const begin = (page: Page) => page.getByRole("button", { name: "Make a key" });
  const keys = (page: Page) => page.getByRole("list", { name: "Keys" }).getByRole("listitem");
  const asked = (page: Page) =>
    page.getByRole("alertdialog", { name: "You have not saved the key yet" });

  test("closing the form while it is being made makes no second one", async ({ page }) => {
    await visit(page, "keys");
    await begin(page).click();
    await name(page).fill("slow");
    await send(page).click();
    // Escape in a field is the field's own.
    await page.getByRole("heading", { name: "A new key" }).click();
    await page.keyboard.press("Escape");
    await expect(name(page)).toBeHidden();
    await expect(keys(page)).toHaveCount(1);
    // Until its answer has come, to nobody.
    await page.waitForTimeout(2000);

    await begin(page).click();
    await expect(name(page)).toHaveValue("slow");
    await send(page).click();
    await expect(page.getByText("It was added, but its key cannot be shown")).toBeVisible();
    await expect(keys(page)).toHaveCount(1);
    await page.getByRole("button", { name: "Make a new key" }).click();
    await expect(page.getByText("example-second-key-for-slow")).toBeVisible();
    await page.getByRole("button", { name: "I have saved it" }).click();
    await expect(page.getByText("example-second-key-for-slow")).toBeHidden();
    await begin(page).click();
    await expect(name(page)).toHaveValue("");
  });

  test("nothing closes a secret that is not saved without asking", async ({ page }) => {
    await visit(page, "keys");
    await begin(page).click();
    await name(page).fill("ops");
    await send(page).click();
    const secret = page.getByText("example-key-for-ops");
    await expect(secret).toBeVisible();
    const here = page.url();

    const ways: Record<string, () => Promise<unknown>> = {
      Escape: () => page.keyboard.press("Escape"),
      "a link": () => page.getByRole("link", { name: "Another page of the console" }).click(),
      back: () => page.goBack(),
      "back again": () => page.goBack(),
    };
    for (const [way, go] of Object.entries(ways)) {
      await go();
      await expect(asked(page), way).toBeVisible();
      await expect(page, way).toHaveURL(here);
      await expect(page.getByRole("button", { name: "Back to the key" })).toBeFocused();
      await expect(page.getByRole("button", { name: "Back to the key" })).toBeEnabled();
      await page.keyboard.press("Enter");
      await expect(asked(page), way).toBeHidden();
      await expect(secret, way).toBeVisible();
    }

    // Escape in the question is no answer to it.
    await page.goBack();
    await expect(asked(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(asked(page)).toBeHidden();
    await expect(secret).toBeVisible();

    // Whoever insists goes where they were going.
    await page.getByRole("link", { name: "Another page of the console" }).click();
    await page.getByRole("button", { name: "Go on without it" }).click();
    await expect(page).toHaveURL(/\/console\/elsewhere$/);
    await expect(secret).toBeHidden();
  });

  test("the browser's back goes on when it is insisted on, and saving it asks nothing", async ({
    page,
  }) => {
    await visit(page, "keys");
    const list = page.url();
    for (const last of ["Go on without it", "I have saved it"]) {
      await begin(page).click();
      await name(page).fill("ops");
      await send(page).click();
      await expect(page.getByText("example-key-for-ops")).toBeVisible();
      if (last === "Go on without it") await page.goBack();
      await page.getByRole("button", { name: last }).click();
      await expect(page).toHaveURL(list);
      await expect(asked(page)).toBeHidden();
      await expect(page.getByText("example-key-for-ops")).toBeHidden();
    }
  });
});
