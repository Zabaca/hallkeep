// Vaultwarden keeps the issuer beside the id, in a table of its own, and refuses whoever comes by another one. Two
// ways out are tried: a line in its database on the way there, and its admin page on the way back.

import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings, compose } from "../common.ts";
import { type Connection, filled, type Moved } from "./moved.ts";

const master = "seven green boats 4711 kept";
const adminToken = "only-for-a-run-that-is-thrown-away";
const folder = "Boats of Kim";

/** One statement in its database, while it is stopped. The image of authentik has what it takes. */
function changes(statement: string) {
  compose("stop", "app");
  const code = [
    "import sqlite3, sys",
    "database = sqlite3.connect('/data/db.sqlite3')",
    "print(database.execute(sys.argv[1]).rowcount)",
    "database.commit()",
  ].join("\n");
  const volume = `${process.env.COMPOSE_PROJECT_NAME}_app:/data`;
  const run = ["run", "--rm", "--no-deps", "-T", "--user", "root", "--volume", volume, "--entrypoint", "python"];
  const said = compose(...run, "authentik-worker", "-c", code, statement);
  compose("start", "app");
  return said.trim();
}

/** Past the page that offers an extension for the browser, and past its welcome. */
async function toTheVault(page: Page) {
  const [later, skip] = [page.getByText("Add it later"), page.getByRole("button", { name: "Skip", exact: true })];
  const vault = page.getByRole("button", { name: "Filter: No folder" });
  await later.or(vault).first().waitFor();
  if (await later.isVisible()) {
    await later.click();
    await page.getByText("Skip to web app").click();
  }
  // It comes a moment after the vault, and only to whoever has not been there yet.
  await skip.waitFor({ timeout: 5_000 }).then(
    () => skip.click(),
    () => {},
  );
  await vault.waitFor();
}

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  const people = async (): Promise<Record<string, string>[]> => {
    await admin.goto(`${appUrl}/admin`);
    const token = admin.locator('input[name="token"]');
    if (await token.isVisible()) {
      await token.fill(adminToken);
      await token.press("Enter");
      await token.waitFor({ state: "detached" });
    }
    return admin.evaluate(async () => (await fetch("/admin/users")).json());
  };
  return {
    known: "hashed_user_id",
    back: `${appUrl}/identity/connect/oidc-signin`,
    verified: true,
    connect: async (connection) => {
      Object.assign(process.env, filled("vaultwarden", connection), { ADMIN_TOKEN: adminToken });
      compose("up", "--detach", "--quiet-pull", "app");
      await answers(admin, "/alive");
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
      const password = page.locator('input[type="password"]');
      // Whoever is refused is back at the first page, where the reason stands for a moment only. The log keeps it.
      const refused = page.getByRole("button", { name: /Use single sign-on/i });
      await password.first().or(refused).first().waitFor();
      if (await refused.isVisible()) {
        const errors = compose("logs", "--no-log-prefix", "app").split("\n").filter((line) => line.includes("[ERROR]"));
        return errors.at(-1) ?? "it is at its first page again, and its log has no reason";
      }
      // The first time they choose their master password, and after that it opens what they have.
      await password.first().fill(master);
      if ((await password.count()) > 1) {
        await password.nth(1).fill(master);
        const breaches = page.getByRole("checkbox", { name: /breaches/i });
        if (await breaches.isChecked()) await breaches.uncheck();
      }
      await page.getByRole("button", { name: /Create account|Set password|Save|Unlock/i }).first().click();
      await expect(page).toHaveURL(/#\/(vault|setup-extension)/, { timeout: 60_000 });
      await toTheVault(page);
      return "";
    },
    leaves: async (page) => {
      await page.getByRole("button", { name: "Add", exact: true }).first().click();
      await page.getByRole("menuitem", { name: "Folder" }).click();
      await page.getByRole("dialog").getByRole("textbox").fill(folder);
      await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
      await page.getByRole("button", { name: `Filter: ${folder}` }).waitFor();
    },
    // Its name can be read only with the key that the master password opens, so it is theirs and whole.
    finds: async (page) => {
      await page.getByRole("button", { name: "Filter: No folder" }).waitFor();
      return (await page.getByRole("button", { name: `Filter: ${folder}` }).count()) > 0;
    },
    besides: {
      refuses: "existing SSO user",
      there: async (from, to) => {
        const [before, now] = [from, to].map((one) => `'${one.issuer}/'`);
        const set = `UPDATE sso_users SET identifier = replace(identifier, ${before}, ${now})`;
        expect(changes(set)).toBe("2");
        await answers(admin, "/alive");
      },
      back: async () => {
        for (const { id } of await people()) {
          const taken = await admin.evaluate(async (id) => {
            const headers = { "content-type": "application/json" };
            return (await fetch(`/admin/users/${id}/sso`, { method: "DELETE", headers })).status;
          }, id);
          expect(taken).toBe(200);
        }
      },
    },
    everybody: async () => (await people()).map((one) => `${one.id} ${one.email}`).sort(),
  };
};
