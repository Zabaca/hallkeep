// Vaultwarden keeps the issuer beside the id, in a table of its own. Until that is changed it refuses everybody who was
// in it before. Two ways are tried: a line in its database on the way there, its admin page on the way back.

import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings, compose } from "../common.ts";
import { type Connection, filled, type Moved } from "./moved.ts";

const master = "seven green boats 4711 kept";
const adminToken = "only-for-a-run-that-is-thrown-away";
const folder = "Boats of Kim";
const file = "/data/db.sqlite3";

/** One statement in its database, while it is stopped. */
function sql(statement: string): string {
  const volume = `${process.env.COMPOSE_PROJECT_NAME}_app:/data`;
  return compose("run", "--rm", "--no-deps", "-T", "--volume", volume, "sqlite", "-cmd", ".timeout 5000", file, statement);
}

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  let before: Connection | undefined;

  const start = async (connection: Connection) => {
    Object.assign(process.env, filled("vaultwarden", connection), { ADMIN_TOKEN: adminToken });
    compose("up", "--detach", "--quiet-pull", "app");
    await answers(admin, "/alive");
  };
  const unlock = async (page: Page) => {
    await page.locator('input[type="password"]').first().fill(master);
    await page.getByRole("button", { name: "Unlock", exact: true }).click();
  };
  return {
    known: "hashed_user_id",
    back: `${appUrl}/identity/connect/oidc-signin`,
    verified: true,
    connect: async (connection) => {
      await start(connection);
    },
    signIn: async (page, email) => {
      await page.goto(`${appUrl}/alive`);
      await page.evaluate(() => {
        localStorage.clear();
        sessionStorage.clear();
      });
      await page.goto(`${appUrl}/#/login`);
      await page.getByRole("textbox").first().fill(email);
      await page.getByRole("button", { name: /Use single sign-on/i }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      const isThere = page.locator('input[type="password"]').first();
      const refused = page.getByText(/Existing SSO user/);
      await isThere.or(refused).first().waitFor();
      if (await refused.isVisible()) return await page.locator("body").innerText();
      console.log(`at ${page.url()}: ${await page.locator("body").innerText()}`);
      await unlock(page);
      await expect(page).toHaveURL(/#\/(vault|setup-extension)/, { timeout: 60_000 });
      return "";
    },
    leaves: async () => {},
    finds: async (page) => {
      await page.goto(`${appUrl}/#/vault`);
      return (await page.getByText(folder).count()) > 0;
    },
    everybody: () => [],
  };
};
