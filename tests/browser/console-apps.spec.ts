import { expect } from "@playwright/test";
import { ask, pictures } from "./console.ts";

pictures(async ({ look, page, hallkeep, apps }) => {
  await look("app", `?open=app.${apps.get("wiki")}`, async () => {
    await page.getByLabel("What people call it").fill("Handbook");
    await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Knowledge" });
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByText("Use theirs")).toBeVisible();
  });

  // What an app sends wrong is in the log as it was sent, which is text and nothing else.
  const [{ client_id }] = await hallkeep.database`SELECT client_id FROM oidc_connections
    WHERE app_id = ${apps.get("wiki")}`;
  const sent = `https://evil.example/<img src=x onerror=alert(1)>${"a".repeat(300)}`;
  const asked = new URLSearchParams({ client_id, redirect_uri: sent });
  const refused = await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`);
  expect(refused.status()).toBe(400);
  await look("wrong-request", "", async () => {
    await expect(page.getByText("what it sent was wrong (redirect address)")).toBeVisible();
    await expect(page.getByText("<img src=x onerror=alert(1)>aaa")).toBeVisible();
  });
});
