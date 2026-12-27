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
        // Another browser, with two apps opened from it.
        await db`INSERT INTO sessions (id, person_id, cookie_hash, expires_at, created_at, last_seen_at)
          SELECT uuidv7(), person_id, decode(repeat('ab', 32), 'hex'), now() + interval '1 day',
            now() - interval '3 days', now() - interval '2 days'
          FROM memberships WHERE id = ${robin?.id}`;
        await db`INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
          SELECT gen_random_uuid(), id, person_id, 'password', created_at FROM sessions
          WHERE cookie_hash = decode(repeat('ab', 32), 'hex')`;
        await db`INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
            session_id, issuer_id, auth_time, methods)
          SELECT gen_random_uuid(), m.organization_id, a.id, m.id, m.person_id, s.id, a.issuer_id,
            s.created_at, '{password}'
          FROM sessions s JOIN memberships m ON m.person_id = s.person_id
          JOIN apps a ON a.organization_id = m.organization_id AND a.name IN ('nextcloud', 'wiki')
          WHERE s.cookie_hash = decode(repeat('ab', 32), 'hex')`;
        await page.goto(`${hallkeep.address}/ways-in`);
        await look("signed-in-places");
        await page.getByRole("button", { name: "Sign out", exact: true }).click();
        await look("signed-out");
        await page.getByText("Another way", { exact: true }).click();
        // Or the picture shows a button as it looks under the pointer.
        await page.mouse.move(0, 0);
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
