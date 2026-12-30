// Grafana goes by the id that it is told, and authentik tells it a hash, as it does when nobody chose otherwise.

import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings } from "../common.ts";
import { api, filled, type Moved, startWith } from "./moved.ts";

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  const theirs = { timezone: "Pacific/Auckland", theme: "light" };
  return {
    known: "hashed_user_id",
    leads: {
      group: "Grafana Admins",
      does: async (page) => (await api(page, "GET", "/api/user/orgs")).body[0].role === "Admin",
    },
    atHand: [
      "Its settings are the variables that begin with GF_ under `app` in the compose file.",
      "Without any login server: local-admin, seven-green-boats-4711.",
      "Kim has a light theme there and the time zone Pacific/Auckland, under Profile. Kim is an admin in it, by the group Grafana Admins at authentik. Lee is a viewer.",
    ],
    back: `${appUrl}/login/generic_oauth`,
    connect: async (connection) => {
      const settings = Object.entries(filled("grafana", connection));
      const variables = settings.map(([field, value]) => [
        field === "root_url" ? "GF_SERVER_ROOT_URL" : `GF_AUTH_GENERIC_OAUTH_${field.toUpperCase()}`,
        value,
      ]);
      startWith({
        ...Object.fromEntries(variables),
        GF_AUTH_GENERIC_OAUTH_NAME: "the company login",
        GF_AUTH_GENERIC_OAUTH_ROLE_ATTRIBUTE_PATH: `contains(groups[*], '${connection.leads}') && 'Admin' || 'Viewer'`,
      });
      await answers(admin, "/api/health");
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/login`);
      await page.getByRole("link", { name: "Sign in with the company login" }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      await page.waitForLoadState("networkidle");
      const { status } = await api(page, "GET", "/api/user");
      return status === 200 ? "" : await page.locator("body").innerText();
    },
    leaves: async (page: Page) => {
      expect((await api(page, "PUT", "/api/user/preferences", theirs)).status).toBe(200);
    },
    finds: async (page) => {
      const { body } = await api(page, "GET", "/api/user/preferences");
      return body.timezone === theirs.timezone && body.theme === theirs.theme;
    },
    everybody: async () => {
      await admin.context().clearCookies();
      await admin.goto(`${appUrl}/api/health`);
      const basic = { authorization: `Basic ${btoa("local-admin:seven-green-boats-4711")}` };
      const { body } = await api(admin, "GET", "/api/users", undefined, basic);
      return body.map((one: Record<string, unknown>) => `${one.id} ${one.login} ${one.email}`);
    },
  };
};
