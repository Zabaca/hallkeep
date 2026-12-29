// Paperless-ngx keeps the id that it is told beside the name of the connection. Here authentik tells it the address.

import { type Browser, expect } from "@playwright/test";
import { answers, appUrl, browserSettings, insideAs } from "../common.ts";
import { api, filled, type Moved, startWith } from "./moved.ts";

export default async (browser: Browser): Promise<Moved> => {
  const anybody = await (await browser.newContext(browserSettings)).newPage();
  let theirs = "";
  const csrf = async (page: import("@playwright/test").Page) => {
    const cookies = await page.context().cookies(appUrl);
    return { "x-csrftoken": cookies.find((one) => one.name.endsWith("csrftoken"))?.value ?? "" };
  };
  return {
    known: "user_email",
    // The name of the connection stands in it, and in what is kept of each person. So it stays "authentik".
    back: `${appUrl}/accounts/oidc/authentik/login/callback/`,
    connect: async (connection) => {
      const settings = filled("paperless-ngx", connection);
      const field = "PAPERLESS_SOCIALACCOUNT_PROVIDERS";
      const providers = JSON.parse(settings[field]!);
      Object.assign(providers.openid_connect.APPS[0], { provider_id: "authentik", name: "the company login" });
      startWith({ ...settings, [field]: JSON.stringify(providers), PAPERLESS_SOCIAL_AUTO_SIGNUP: "true" });
      await answers(anybody, "/accounts/login/");
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/accounts/login/`);
      const login = { name: /the company login/ };
      await page.getByRole("link", login).or(page.getByRole("button", login)).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      await page.waitForLoadState("networkidle");
      return page.url().includes("/dashboard") ? "" : `${page.url()} ${await page.locator("body").innerText()}`;
    },
    // A token of their own for its API.
    leaves: async (page) => {
      const made = await api(page, "POST", "/api/profile/generate_auth_token/", {}, await csrf(page));
      expect(made.status).toBe(200);
      theirs = made.body;
      expect(theirs).toMatch(/^[0-9a-f]{40}$/);
    },
    finds: async (page) => (await api(page, "GET", "/api/profile/")).body.auth_token === theirs,
    everybody: () => {
      const code = [
        "import json",
        "from django.contrib.auth.models import User",
        "own = ['consumer', 'AnonymousUser']",
        "all = User.objects.exclude(username__in=own).order_by('id')",
        "known = lambda u: [f'{a.provider}/{a.uid}' for a in u.socialaccount_set.all()]",
        "print(json.dumps([f'{u.id} {u.username} {u.email} {known(u)}' for u in all]))",
      ].join("\n");
      const said = insideAs("paperless", "app", "python3", "manage.py", "shell", "-c", code);
      return JSON.parse(said.trim().split("\n").at(-1)!);
    },
  };
};
