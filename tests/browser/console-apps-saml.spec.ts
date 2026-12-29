import type { Page } from "@playwright/test";
import { ask, beside, northwind, pictures } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";
import { SamlApp } from "./saml-app.ts";

/** A wiki that uses SAML, in the place of the one that is there. */
async function addWiki(hallkeep: Hallkeep, page: Page): Promise<SamlApp> {
  await ask(page, hallkeep, "DELETE", "/apps/wiki");
  return SamlApp.add(hallkeep);
}

test("the page of an app with SAML says how it is connected and changes what every app has", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const wiki = await addWiki(hallkeep, page);
  await page.goto(`${home}/apps`);
  await page.getByRole("button", { name: /^App Wiki/ }).click();
  const app = beside(page);
  await expect(app.getByRole("heading", { level: 1 })).toHaveText("Wiki");
  const connection = app.getByLabel("How it is connected");
  await expect(connection).toBeHidden();
  await app.getByText("Advanced").click();
  await expect(connection.getByLabel("What the app calls itself")).toHaveValue(`${wiki.address}/metadata`);
  await expect(connection.getByLabel("Where it takes answers, 1")).toHaveValue(`${wiki.address}/acs`);
  await expect(connection.getByRole("radio", { name: /^Their email address/ })).toBeChecked();
  // Nothing of OpenID Connect, with which nobody could connect it.
  await expect(app).not.toContainText(/client|PKCE|has not (been )?tried/i);

  await expect(app).not.toContainText("no place here");
  await app.getByLabel("What people call it").fill("Handbook");
  await app.getByLabel("Where the list of apps leads").fill("https://wiki.example.com/");
  await app.getByRole("button", { name: "Save" }).click();
  await expect(app.getByRole("heading", { level: 1 })).toHaveText("Handbook");
  await expect(app).not.toContainText("has no place for");

  await app.getByRole("button", { name: "Turn Handbook off" }).click();
  // Nothing reaches the app, so nobody is out of it by this.
  const asks = page.getByRole("alertdialog");
  await expect(asks).toContainText("Whoever is in it now stays in until it ends that itself");
  await expect(asks).not.toContainText("Every sign-in");
  await page.getByRole("button", { name: "Yes, turn Handbook off" }).click();
  await app.getByRole("button", { name: "Turn Handbook on" }).click();
  await expect(app.getByRole("button", { name: "Turn Handbook off" })).toBeVisible();

  await app.getByRole("button", { name: "Remove Handbook" }).click();
  await expect(asks).not.toContainText("secret");
  // Nobody has come to it, so whoever set it up can do so again.
  await expect(asks).toContainText("Its addresses and its certificates for SAML.");
  await expect(asks).toContainText("stays in until it ends that itself");
  await expect(asks).not.toContainText("for good");
  // Somebody has come to it by then, whom it knows by an id of their own: each is said, and once.
  await hallkeep.database`INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
    SELECT a.organization_id, a.id, m.person_id, 'robin-before' FROM apps a
    JOIN memberships m ON m.organization_id = a.organization_id WHERE a.name = 'wiki' LIMIT 1`;
  await page.getByRole("button", { name: "Yes, remove Handbook" }).click();
  await expect(asks.getByText("goes_for_good")).toBeVisible();
  await expect(asks.getByText("known there by an id of their own")).toHaveCount(1);
  await expect(asks.getByText(/its certificates/i)).toHaveCount(1);
  await expect(asks).toContainText("What was set up in it for SAML goes for good");
  await page.getByRole("button", { name: "Yes, remove Handbook" }).click();
  await expect(page.getByRole("button", { name: /^App Handbook/ })).toHaveCount(0);
  wiki.stop();
});

pictures(async ({ look, page, hallkeep }) => {
  const wiki = await addWiki(hallkeep, page);
  const { id } = await ask(page, hallkeep, "GET", "/apps/wiki");
  await look("app-saml", `/apps?open=app.${id}`, async () => {
    await beside(page).getByText("Advanced").click();
  });
  wiki.stop();
});
