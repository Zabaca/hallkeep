// A secret is given once. What a form does when the answer that had it is lost.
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
