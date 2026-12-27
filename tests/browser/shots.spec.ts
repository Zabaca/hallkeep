// Pictures of every page, to look at beside the design: `bun run shots`, and then shots/.

import { createHash } from "node:crypto";
import { test, setUp } from "./hallkeep.ts";
import { tour } from "./tour.ts";

test.skip(process.env.SHOTS === undefined, "pictures are taken with `bun run shots`");

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`pictures at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device,
      page,
      context,
    }) => {
      test.slow();
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const shoot = async (name: string) => {
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({
          path: `shots/${name}-${width}-${colorScheme}.png`,
          fullPage: true,
        });
      };
      await page.goto(hallkeep.address);
      await shoot("not-set-up");
      await page.goto(await hallkeep.setupLink());
      await shoot("setup");
      await page.getByRole("button").click();
      await page.getByText("Fill this in.").first().waitFor();
      await shoot("setup-mistakes");
      await setUp(hallkeep, page);
      await shoot("apps-none");
      await page.goto(`${hallkeep.address}/passkeys/new`);
      await shoot("another-passkey");
      await page.goto(hallkeep.recoveryLink());
      await shoot("recover");

      const titles = ["Google Workspace", "Slack", "Notion", "Grafana", "GitLab", "Nextcloud", "Figma"];
      const db = hallkeep.database;
      for (const title of titles) {
        const id = crypto.randomUUID();
        const name = title.toLowerCase().replace(" ", "-");
        // One of them leads nowhere.
        const launch = title === "Notion" ? null : `https://${name}.example.com/`;
        await db`INSERT INTO apps (id, organization_id, issuer_id, name, title, launch_address)
          SELECT ${id}, o.id, i.id, ${name}, ${title}, ${launch} FROM organizations o, issuers i`;
        await db`INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
          SELECT id, ${id}, id FROM organizations`;
        await db`INSERT INTO access (id, organization_id, app_id, membership_id)
          SELECT gen_random_uuid(), organization_id, ${id}, id FROM memberships`;
      }
      await page.goto(`${hallkeep.address}/apps`);
      await shoot("apps");

      const cookies = await context.cookies();
      const browser = cookies.find((cookie) => cookie.name.endsWith("hk_browser"))?.value ?? "";
      const hash = createHash("sha256").update(browser).digest();
      const request = crypto.randomUUID();
      await db`DELETE FROM access WHERE app_id = (SELECT id FROM apps WHERE name = 'grafana')`;
      await db`INSERT INTO pending_requests
          (id, browser_hash, app_id, app_name, app_title, continue_at, expires_at)
        SELECT ${request}, ${hash}, id, name, title, '/continue', now() + interval '1 hour'
        FROM apps WHERE name = 'grafana'`;
      await page.goto(`${hallkeep.address}/no-access?request=${request}`);
      await shoot("no-access");
      await page.getByRole("button", { name: "Sign in as someone else" }).click();
      await page.getByRole("button", { name: "Use your passkey" }).waitFor();
      await shoot("sign-in");
      await page.getByText("Another way").click();
      await shoot("sign-in-another-way");
      await device.recognises(false);
      await page.getByRole("button", { name: "Use your passkey" }).click();
      await page.getByRole("alert").waitFor();
      await shoot("sign-in-trouble");
      await device.recognises(true);
      await page.goto(`${hallkeep.address}/sign-in`);
      await page.getByRole("button", { name: "Use your passkey" }).click();
      await page.waitForURL("**/console/northwind-dental");
      await tour(hallkeep, page, shoot);
    });
  }
}
