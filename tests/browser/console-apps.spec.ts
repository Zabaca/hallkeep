import { expect } from "@playwright/test";
import { ask, pictures } from "./console.ts";

pictures(async ({ look, page, hallkeep, apps }) => {
  await look("app", `?open=app.${apps.get("wiki")}`, async () => {
    await page.getByLabel("What people call it").fill("Handbook");
    await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Knowledge" });
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByText("Use theirs")).toBeVisible();
  });

  // What an app sends wrong is in the log as it was sent, which is text and nothing else. Of an address
  // only what is known is kept, so this is in the scope.
  const [{ client_id, address }] = await hallkeep.database`SELECT client_id,
    redirect_addresses[1] AS address FROM oidc_connections WHERE app_id = ${apps.get("wiki")}`;
  const scope = `<img src=x onerror=alert(1)>${"a".repeat(300)}`;
  const asked = new URLSearchParams({
    client_id,
    redirect_uri: address,
    response_type: "code",
    scope,
  });
  const refused = await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`, {
    maxRedirects: 0,
  });
  expect(refused.headers()["location"]).toContain("error=invalid_scope");
  await look("wrong-request", "", async () => {
    await expect(page.getByText("what it sent was wrong (scope)")).toBeVisible();
    await expect(page.getByText("<img src=x onerror=alert(1)>aaa")).toBeVisible();
  });
});
