import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { ask } from "./console.ts";
import { expect, setUp, test } from "./hallkeep.ts";

/** The page of one, by its own id: the organization in the address has two names. */
const pageOf = (link: string) => new RegExp(`/approvals/[^/]+/${link.split("/").pop()}(\\?|$)`);
const heading = (page: Page) => page.getByRole("heading", { level: 1 });

test("someone reads what an agent asks for, and says yes or no with the keyboard alone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const first = hallkeep.asks("rules", "change", "--idle-minutes", "45");
  const second = hallkeep.asks("key", "create", "deploy-agent", "--role", "admin");
  await page.goto(`${hallkeep.address}/apps`);
  await page.getByRole("link", { name: "See what agents ask for" }).click();
  await expect(heading(page)).toHaveText("2 things wait for a yes");
  await page.getByRole("link", { name: /Change how everyone signs in/ }).click();
  await expect(page).toHaveURL(pageOf(first));
  await expect(heading(page)).toHaveText('The agent "owner" asks to change how everyone signs in');

  const yes = page.getByRole("button", { name: "Yes, change how everyone signs in" });
  await yes.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Robin Vega said yes just now. It is done.")).toBeVisible();
  await expect(page).toHaveURL(pageOf(first));
  await expect(page.getByRole("button")).toHaveCount(0);

  await page.goto(second);
  await page.getByRole("button", { name: "No, change nothing" }).click();
  await expect(page.getByText("Robin Vega said no just now.")).toBeVisible();
  await page.getByRole("link", { name: "See what else waits" }).click();
  await expect(heading(page)).toHaveText("Nothing waits for you");
  await page.goBack();
  await page.getByRole("link", { name: "Back to the console" }).click();
  await expect(page).toHaveURL(/\/console\/[a-z0-9-]+$/);
});

test("a yes long after signing in takes a new sign-in, which leads back", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const link = hallkeep.asks("rules", "change", "--idle-minutes", "45");
  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    UPDATE hallkeep.session_proofs SET proven_at = now() - interval '1 hour';
    SET session_replication_role = origin`);
  await page.goto(link);
  await page.getByRole("link", { name: "Sign in again" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(pageOf(link));
  await page.getByRole("button", { name: "Yes, change how everyone signs in" }).click();
  await expect(page.getByText("Robin Vega said yes just now. It is done.")).toBeVisible();
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`it can be read at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await setUp(hallkeep, page);
      hallkeep.manage();
      const look = async (name: string) => {
        const { violations } = await new AxeBuilder({ page }).analyze();
        expect(violations).toEqual([]);
        const wide = await page.evaluate(() => document.documentElement.scrollWidth);
        expect(wide).toBeLessThanOrEqual(width);
        if (process.env.SHOTS === undefined) return;
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({
          path: `shots/${name}-${width}-${colorScheme}.png`,
          fullPage: true,
        });
      };
      hallkeep.run("app", "add", "wiki", "--redirect", "https://wiki.example.com/callback");
      const key = "key create nightly-deploys-of-the-public-website --role admin --app wiki";
      const link = hallkeep.asks(...key.split(" "));
      hallkeep.asks("rules", "change", "--idle-minutes", "45", "--second-step", "true");
      await page.goto(`${hallkeep.address}/approvals`);
      await look("approvals");
      // One that hides behind a name, with all that is said of it then.
      hallkeep.run("group", "add", "staff");
      hallkeep.run("access", "grant", "--app", "wiki", "--group", "staff");
      hallkeep.run("app", "change", "wiki", "--title", "Empty test page");
      const hidden = ["app", "change", "wiki", "--redirect", "https://elsewhere.example.com/back"];
      await page.goto(hallkeep.asks(...hidden));
      await expect(page.getByText('was called "wiki" until')).toBeVisible();
      await look("approval-hidden");
      await page.goto(link);
      await look("approval");
      await page.getByRole("button", { name: "No, change nothing" }).click();
      await page.getByText("Nothing was changed.").waitFor();
      await look("approval-answered");
      // Asked again, it waits again, and says above the answers that it was refused.
      await page.goto(hallkeep.asks(...key.split(" ")));
      await expect(page.getByText("You said no to the same request just now.")).toBeVisible();
      await look("approval-asked-again");
      await page.goto(`${hallkeep.address}/apps`);
      await look("apps-with-approvals");
      // Robin ends the agent that asked about Robin. That is said, and leads to where it is done by hand.
      const own = ["person", "change", "robin@example.com", "--address", "robin.vega@example.com"];
      const about = hallkeep.asks(...own);
      await page.goto(about);
      const organization = new URL(about).pathname.split("/")[2];
      const ended = await page.evaluate(async (at) => {
        const headers = { "content-type": "application/json" };
        return (await fetch(at, { method: "DELETE", headers, body: "{}" })).status;
      }, `/api/v1/organizations/${organization}/agents/owner`);
      expect(ended).toBe(200);
      await page.reload();
      await page.getByText("ended the agent that asked for this").waitFor();
      await look("approval-agent-ended");
      await page.getByRole("link", { name: "Do it by hand" }).click();
      await expect(page.getByRole("heading", { name: "Robin Vega" })).toBeVisible();
    });
  }
}

test("what an agent asks for is not set as an organization's own words are", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const key = await ask<{ secret: string }>(page, hallkeep, "POST", "/keys", {
    agent: "helper-agent",
    role: "admin",
    expires_in_days: 5,
  });
  const look = `${hallkeep.address}/api/v1/organizations/northwind-dental/look`;
  const asked = await page.request.patch(look, {
    headers: { authorization: `Bearer ${key.secret}` },
    data: { line: "Ask the front desk." },
  });
  await page.goto((await asked.json()).approval.page);
  // An organization's line has a bar at its side. Hallkeep's own list of what is asked has none.
  const list = page.locator("main ul").first();
  await expect(list).toContainText("Ask the front desk.");
  expect(await list.evaluate((one) => getComputedStyle(one).borderInlineStartWidth)).toBe("0px");
});

