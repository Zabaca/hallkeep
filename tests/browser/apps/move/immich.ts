// Immich keeps the id that it is told with each person, and lets in nobody whose address has another one.

import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings } from "../common.ts";
import { api, filled, type Moved, startWith } from "./moved.ts";

const local = { email: "admin@example.com", password: "seven-green-boats-4711" };
const album = "Boats of Kim";

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  const asked = async (page: Page, method: string, path: string, body?: unknown) => {
    const answer = await api(page, method, `/api${path}`, body);
    if (answer.status >= 300) throw new Error(`${method} ${path}: ${answer.status} ${JSON.stringify(answer.body)}`);
    return answer.body;
  };
  let made = false;
  return {
    known: "hashed_user_id",
    back: `${appUrl}/auth/login`,
    connect: async (connection) => {
      if (!made) {
        startWith({});
        await answers(admin, "/api/server/ping");
        await asked(admin, "POST", "/auth/admin-sign-up", { ...local, name: "Local admin" });
        await asked(admin, "POST", "/auth/login", local);
        made = true;
      }
      const settings = filled("immich", connection);
      // What the page with its settings writes.
      const config = await asked(admin, "GET", "/system-config");
      Object.assign(config.oauth, {
        enabled: true,
        issuerUrl: settings.issuer_url,
        clientId: settings.client_id,
        clientSecret: settings.client_secret,
        buttonText: "Company login",
      });
      await asked(admin, "PUT", "/system-config", config);
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/auth/login`);
      await page.getByRole("button", { name: "Company login" }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      const inside = expect.poll(async () => (await api(page, "GET", "/api/users/me")).status, { timeout: 20_000 });
      return inside.toBe(200).then(
        () => "",
        () => page.locator("body").innerText(),
      );
    },
    leaves: async (page) => {
      await asked(page, "POST", "/albums", { albumName: album });
    },
    finds: async (page) => {
      const albums: { albumName: string }[] = await asked(page, "GET", "/albums");
      return albums.some((one) => one.albumName === album);
    },
    everybody: async () => {
      const all: { id: string; email: string }[] = await asked(admin, "GET", "/admin/users");
      return all.map((one) => `${one.id} ${one.email}`).sort();
    },
  };
};
