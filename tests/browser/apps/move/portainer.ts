// Portainer keeps no id of the login server at all. A person's name there is what "User identifier" picks, here the
// address.

import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings, compose } from "../common.ts";
import { api, filled, type Moved, startWith } from "./moved.ts";

const local = { Username: "admin", Password: "seven-green-boats-4711" };

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  let made = false;
  const asked = async (method: string, path: string, body?: unknown, headers = {}) =>
    (await api(admin, method, `/api${path}`, body, headers)).body;
  const me = async (page: Page) => (await api(page, "GET", "/api/users/me")).body;
  return {
    known: "hashed_user_id",
    withoutPkce: true,
    back: appUrl,
    connect: async (connection) => {
      if (!made) {
        startWith({});
        await answers(admin, "/api/system/status");
        const setup = /setup_token=(\S+)/.exec(compose("logs", "--no-log-prefix", "app"))?.[1] ?? "";
        expect((await asked("POST", "/users/admin/init", local, { "x-setup-token": setup })).Id).toBe(1);
      }
      // The answer sets the cookie that the page goes by.
      expect((await asked("POST", "/auth", local)).jwt).toBeTruthy();
      await admin.goto(`${appUrl}/#!/home`);
      await admin.reload();
      await expect(admin).toHaveURL(/#!\/(home|init|wizard)/);
      await admin.goto(`${appUrl}/#!/settings/auth`);
      if (!made) {
        await admin.getByText("OAuth", { exact: true }).click();
        await admin.getByText("Custom", { exact: true }).click();
        await admin.locator("label").filter({ hasText: "Automatic user provisioning" }).first().click();
      }
      for (const [field, value] of Object.entries(filled("portainer", connection))) {
        const label = admin.locator("label", { hasText: new RegExp(`^\\s*${field}`) });
        await admin.locator(".form-group").filter({ has: label }).locator("input").fill(value);
      }
      await admin.getByRole("button", { name: /Save settings/i }).click();
      const at = connection.authorization_address;
      await expect.poll(async () => (await asked("GET", "/settings")).OAuthSettings?.AuthorizationURI).toBe(at);
      made = true;
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/#!/auth`);
      // Only the part after the # is another, so the page would stay as it is.
      await page.reload();
      const button = page.getByRole("button", { name: /Login with/i });
      await button.or(page.getByRole("link", { name: /Login with/i })).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      const inside = expect.poll(async () => typeof (await me(page))?.Id, { timeout: 30_000 }).toBe("number");
      return inside.then(
        () => "",
        () => page.locator("body").innerText(),
      );
    },
    leaves: async (page) => {
      await page.goto(`${appUrl}/#!/account`);
      await page.getByText("Dark Theme").click();
      await expect.poll(async () => (await me(page)).ThemeSettings?.color).toBe("dark");
    },
    finds: async (page) => (await me(page)).ThemeSettings?.color === "dark",
    everybody: async () => {
      const { jwt } = await asked("POST", "/auth", local);
      const all = await asked("GET", "/users", undefined, { authorization: `Bearer ${jwt}` });
      return all.map((one: { Id: number; Username: string; Role: number }) => `${one.Id} ${one.Username} ${one.Role}`);
    },
  };
};
