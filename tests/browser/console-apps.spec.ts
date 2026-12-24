import { expect } from "@playwright/test";
import { ask, pictures } from "./console.ts";

pictures(async ({ look, page, hallkeep, apps }) => {
  await look("app", `?open=app.${apps.get("wiki")}`, async () => {
    await page.getByLabel("What people call it").fill("Handbook");
    await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Knowledge" });
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByText("Use theirs")).toBeVisible();
  });
});
