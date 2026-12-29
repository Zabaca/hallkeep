// Adding an app that python3-saml makes in the console, by each of the three ways, and signing in to it.
// `scripts/test-saml` starts the app, and says where it is.

import type { Page } from "@playwright/test";
import { title } from "./console.ts";
import { expect, setUp, test } from "./hallkeep.ts";

const app = process.env.HALLKEEP_SAML_APP ?? "";
test.use({ permissions: ["clipboard-read", "clipboard-write"] });
test.skip(app === "", "scripts/test-saml runs it");

const read = async (page: Page, pasted: string) => {
  await page.getByLabel("Its metadata: the link, or the text of the file").fill(pasted);
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(page.getByText(`It calls itself ${app}/metadata.`)).toBeVisible();
  await expect(page.getByText("It says that it signs its requests.")).toBeVisible();
  // It gave its certificate too, so this can be asked of it.
  await page.locator("details.advanced > summary").click();
  await page.getByLabel("Its requests have to be signed").check();
};

const ways: { how: string; fill: (page: Page) => Promise<unknown> }[] = [
  {
    how: "the text of its metadata",
    fill: async (page) => read(page, await (await fetch(`${app}/metadata`)).text()),
  },
  { how: "the link to it", fill: (page) => read(page, `${app}/metadata`) },
  {
    how: "what is typed",
    fill: async (page) => {
      await page.getByLabel("What the app calls itself", { exact: true }).fill(`${app}/metadata`);
      await page.getByLabel("Where it takes answers, 1", { exact: true }).fill(`${app}/acs`);
    },
  },
];

test("somebody signs in to a real app however it was added", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(120_000);
  await setUp(hallkeep, page);
  // Apps are told no address that nobody has said is theirs.
  hallkeep.manage();
  hallkeep.run("vouch", "robin@example.com", "--yes");
  const home = `${hallkeep.address}/console/northwind-dental`;
  for (const { how, fill } of ways) {
    await page.goto(`${home}/apps?open=new-app.any-saml`);
    const make = page.getByRole("button", { name: "Make the certificate" });
    await expect(page.getByRole("button", { name: "Copy Metadata address" })).toBeVisible();
    if (await make.isVisible()) {
      await make.click();
      await expect(page.getByText("The certificate is made.")).toBeVisible();
    }
    await page.getByLabel("What is it called?").fill("Wiki");
    await fill(page);
    await page.getByRole("button", { name: "Add the app" }).click();
    await expect(title(page), how).toHaveText("Wiki");

    // What the page says to put there, put there.
    await page.getByRole("button", { name: "Copy Metadata address" }).click();
    const address = await page.evaluate(() => navigator.clipboard.readText());
    const metadata = await (await fetch(address)).text();
    const put = await fetch(`${app}/set-up`, { method: "POST", body: metadata });
    expect(put.status, how).toBe(200);
    await page.goto(app);
    const hello = `Robin Vega is robin@example.com, on ${app}/first?page=1&more=<2>`;
    await expect(page.locator("body"), how).toHaveText(hello);

    await page.goto(`${home}/apps`);
    const removed = await page.request.delete(
      `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/wiki`,
      { headers: { origin: hallkeep.address } },
    );
    expect(removed.ok(), `${how}: ${await removed.text()}`).toBe(true);
  }
});
