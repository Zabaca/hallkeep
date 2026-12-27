// Pictures of every page that a person meets, for someone to look at. With PICTURES set to a folder:
//
//   PICTURES=/tmp/pages scripts/test-browser pictures.spec.ts

import type { Page } from "@playwright/test";
import { anotherOrganization, App } from "./app.ts";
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

      test("the way to an app, and what goes wrong", async ({ hallkeep, device, page }) => {
        test.slow();
        const look = take(page);
        const open = (path: string) => page.goto(`${hallkeep.address}${path}`);
        await open("/");
        await look("not-set-up");
        await page.goto(await hallkeep.setupLink());
        await look("setup");
        await page.getByRole("button", { name: "Make your passkey" }).click();
        await page.getByText("Fill this in.").first().waitFor();
        await look("setup-mistake");
        await setUp(hallkeep, page);
        hallkeep.manage();
        const app = await App.add(hallkeep, "wiki");
        try {
          const [{ client_id }] = await hallkeep.database`SELECT client_id FROM oidc_connections`;
          const tries = `/oauth/try?client_id=${client_id}`;
          await open("/oauth/authorize?client_id=none");
          await look("app-unknown");
          await open(`/oauth/authorize?client_id=${client_id}&redirect_uri=https://example.com/`);
          await look("app-address-wrong");
          await open("/oauth/continue?request=none");
          await look("request-over");
          await open(tries);
          await look("trial");
          await page.goto(app.address);
          await look("no-access");
          hallkeep.run("access", "grant", "--app", "wiki", "--person", "robin@example.com");
          await hallkeep.database`UPDATE apps SET disabled_at = now()`;
          await page.reload();
          await look("app-off");
          await hallkeep.database`UPDATE apps SET disabled_at = NULL`;
          await anotherOrganization(hallkeep);
          await page.goto(app.address);
          await look("choose");
          await page.getByRole("link", { name: "Open it in Southwind" }).click();
          await page.getByText("Hello Robin Vega").waitFor();
          await open("/oauth/sign-out?id_token_hint=none");
          await look("sign-out-wrong");
          await page.goto(await app.signOut(false));
          await look("sign-out-from-app");
          await page.getByRole("button", { name: "Yes, sign me out" }).click();
          await look("signed-out-from-app");
          await page.goto(app.address);
          await look("sign-in-for-app");
          await device.recognises(false);
          await page.getByRole("button", { name: "Use your passkey" }).click();
          await page.getByRole("alert").waitFor();
          await look("sign-in-trouble");
          await device.recognises(true);
          await open("/sign-in");
          await page.getByRole("button", { name: "Use your passkey" }).click();
          await page.waitForURL(/\/(console|apps)/);
          // The sign-in grows old on a page that changes something.
          await open("/ways-in");
          await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '1 hour'`;
          await page.getByRole("button", { name: "Send a code to it" }).click();
          await look("sign-in-again");
        } finally {
          app.stop();
        }
      });

      test("the other ways in", async ({ hallkeep, device: _, page }) => {
        test.slow();
        await setUp(hallkeep, page);
        await tour(hallkeep, page, take(page));
      });
    });
  }
}
