// Nextcloud makes a person's own id of the id that it is told and the number of the provider, so the provider stays and
// its settings change. The app user_oidc comes from Nextcloud's store, so this needs the internet.

import { type Browser, expect } from "@playwright/test";
import { answers, appUrl, browserSettings, insideAs } from "../common.ts";
import { api, filled, type Moved, startWith } from "./moved.ts";

const occ = (...words: string[]) => insideAs("www-data", "app", "php", "occ", ...words);
const file = "/remote.php/webdav/boats.txt";

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  let made = false;
  return {
    known: "hashed_user_id",
    back: `${appUrl}/apps/user_oidc/code`,
    connect: async (connection) => {
      if (!made) {
        startWith({});
        await answers(admin, "/login");
        occ("app:disable", "firstrunwizard");
        occ("app:install", "user_oidc");
        occ("security:certificates:import", "/certs/ca.crt");
        // Both login servers are at private addresses here.
        occ("config:system:set", "allow_local_remote_servers", "--type=boolean", "--value=true");
        made = true;
      }
      const settings = filled("nextcloud", connection);
      // The same as its page in the administration: it changes the provider of this name, if there is one.
      const words = {
        clientid: settings["Client ID"],
        clientsecret: settings["Client secret"],
        discoveryuri: settings["Discovery endpoint"],
        scope: settings.Scope,
      };
      occ("user_oidc:provider", "company-login", ...Object.entries(words).map(([name, value]) => `--${name}=${value}`));
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/login`);
      await page.getByRole("link", { name: /company-login/ }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl && !url.pathname.endsWith("/user_oidc/code"));
      await page.waitForLoadState("load");
      const headers = { "OCS-APIRequest": "true" };
      const { status } = await api(page, "GET", "/ocs/v2.php/cloud/user?format=json", undefined, headers);
      return status === 200 ? "" : page.locator("body").innerText();
    },
    leaves: async (page) => {
      const requesttoken = await page.locator("head").getAttribute("data-requesttoken");
      expect((await api(page, "PUT", file, "two boats", { requesttoken })).status).toBe(201);
    },
    finds: async (page) => {
      const requesttoken = await page.locator("head").getAttribute("data-requesttoken");
      return (await api(page, "GET", file, undefined, { requesttoken })).status === 200;
    },
    everybody: () => Object.entries(JSON.parse(occ("user:list", "--output=json"))).map((one) => one.join(" ")),
  };
};
