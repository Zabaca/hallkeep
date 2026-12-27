// Pictures of every page that a person meets, for someone to look at. With PICTURES set to a folder:
//
//   PICTURES=/tmp/pages scripts/test-browser pictures.spec.ts

import type { Page } from "@playwright/test";
import { ask, northwind } from "./console.ts";
import { expect, setUp, test } from "./hallkeep.ts";
import { tour } from "./tour.ts";

const folder = process.env.PICTURES;
test.skip(folder === undefined, "Only with PICTURES set to a folder.");

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test.describe(`${width} px, ${colorScheme}`, () => {
      const take = (page: Page) => (name: string) =>
        page.screenshot({
          path: `${folder}/${name}-${width}-${colorScheme}.png`,
          fullPage: true,
        });
      test.beforeEach(async ({ page }) => {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      });

      test("the first pages", async ({ hallkeep, device: _, page }) => {
        const look = take(page);
        const { people, apps } = await northwind(hallkeep, page);
        await page.goto(`${hallkeep.address}/apps`);
        await look("apps-none");
        const db = hallkeep.database;
        const [robin] = await db`SELECT id FROM memberships WHERE name = 'Robin Vega'`;
        for (const app of apps.values()) {
          await ask(page, hallkeep, "POST", "/access", { app, person: robin?.id });
        }
        await db`UPDATE apps SET launch_address = 'https://' || name || '.example.com/'
          WHERE name <> 'patient-recall'`;
        await page.goto(`${hallkeep.address}/apps`);
        await look("apps");
        await page.keyboard.press("Tab");
        for (let tabs = 0; tabs < 6; tabs++) await page.keyboard.press("Tab");
        await look("apps-keyboard");
        await page.getByRole("button", { name: "Sign out" }).click();
        await look("signed-out");
        await page.getByText("Another way", { exact: true }).click();
        await look("sign-in-another-way");
        await page.goto(`${hallkeep.address}/sign-in`);
        await look("sign-in");
        await page.getByRole("button", { name: "Use your passkey" }).click();
        await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
        await page.goto(`${hallkeep.address}/passkeys/new`);
        await look("passkey-new");
        await page.goto(`${hallkeep.address}/sign-out`);
        await look("sign-out");
        await page.goto(`${hallkeep.address}/none`);
        await look("no-page");
      });

      test("the other ways in", async ({ hallkeep, device: _, page }) => {
        test.slow();
        await setUp(hallkeep, page);
        await tour(hallkeep, page, take(page));
      });
    });
  }
}
