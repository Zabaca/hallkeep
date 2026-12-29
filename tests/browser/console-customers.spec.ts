import { beside, northwind } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

test("an app's own key is let make customers, and the words about a key for it say so", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const grafana = `${home}/apps?open=app.${apps.get("grafana")}`;
  await page.goto(grafana);
  const advanced = beside(page).locator("details.advanced");
  await advanced.locator("summary").click();
  await expect(advanced.getByText("a person here is asked.")).toBeVisible();
  await advanced.getByRole("button", { name: "Let it make customers without asking" }).click();
  await expect(advanced.getByRole("button", { name: "Ask a person again" })).toBeVisible();
  await expect(advanced.getByText("without asking you.")).toBeVisible();

  await page.goto(`${home}/agents`);
  await page.getByRole("button", { name: "Add an agent" }).first().click();
  const form = beside(page);
  await form.getByText("Changes things, as an admin does").click();
  await form.locator("details.advanced summary").click();
  const said = "With a key for Grafana, its server makes customers without asking anybody";
  await expect(form.getByText(said)).toHaveCount(0);
  await form.getByRole("checkbox", { name: "Grafana" }).check();
  await expect(form.getByText(said)).toBeVisible();
  await form.getByLabel("Name").fill("grafana-server");
  await form.getByRole("button", { name: "Add the agent" }).click();
  await expect(beside(page).getByText(said)).toBeVisible();

  await page.goto(grafana);
  await beside(page).locator("details.advanced summary").click();
  await beside(page).getByRole("button", { name: "Ask a person again" }).click();
  await expect(beside(page).getByText("a person here is asked.")).toBeVisible();
});
