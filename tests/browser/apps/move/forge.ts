// Gitea and Forgejo, which are alike: an authentication source is made once, and the move changes that same one.

import { type Browser, expect } from "@playwright/test";
import { answers, appUrl, browserSettings, insideAs } from "../common.ts";
import { filled, type Moved, startWith } from "./moved.ts";

/** It is in the redirect address, so it stays as it is. */
const name = "company-login";
const password = "seven-green-boats-4711";

export async function forge(browser: Browser, app: string, at: { sources: string; known: string }): Promise<Moved> {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  const command = (...words: string[]) => insideAs("git", "app", app, "admin", "user", ...words);
  let made = false;
  return {
    known: at.known,
    withoutPkce: true,
    atHand: [
      `Its settings for signing in are in its own pages, at ${appUrl}${at.sources}, for an admin.`,
      `Without any login server: local-admin, ${password}.`,
      "Kim has a private repository in it, kim/boats. Lee does not see it.",
    ],
    back: `${appUrl}/user/oauth2/${name}/callback`,
    connect: async (connection) => {
      // The two templates write the same names with other capitals.
      const settings = Object.fromEntries(
        Object.entries(filled(app, connection)).map(([field, value]) => [field.toLowerCase(), value]),
      );
      if (!made) {
        startWith({ SET_USERNAME: settings.username!, SET_ENABLE_AUTO_REGISTRATION: "true" });
        await answers(admin);
        const words = ["--admin", "--username", "local-admin", "--password", password, "--email", "admin@example.com"];
        await expect.poll(() => command("create", ...words, "--must-change-password=false")).toContain("successfully");
      }
      await admin.context().clearCookies();
      await admin.goto(`${appUrl}/user/login`);
      await admin.getByRole("textbox", { name: /Username or Email/i }).fill("local-admin");
      await admin.getByLabel("Password").first().fill(password);
      await admin.getByRole("button", { name: /^Sign in$/i }).click();
      await expect(admin).toHaveTitle(/local-admin|Dashboard/);
      await admin.goto(`${appUrl}${at.sources}/${made ? "1" : "new"}`);
      const three = ["Client ID (Key)", "Client Secret", "OpenID Connect Auto Discovery URL"];
      if (!made) {
        await admin.locator("#auth_type").locator("..").click();
        await admin.getByRole("option", { name: "OAuth2" }).click();
        await admin.getByLabel(/^Authentication name/i).fill(name);
        await admin.locator("#oauth2_provider").locator("..").click();
        await admin.getByRole("option", { name: settings["oauth2 provider"]! }).click();
        three.push("Additional Scopes");
      }
      for (const field of three) await admin.getByLabel(field).fill(settings[field.toLowerCase()]!);
      await admin.getByRole("button", { name: /^(Add|Update) authentication/i }).click();
      await expect(admin.locator("body")).toContainText(/has been (added|updated)/i);
      made = true;
    },
    signIn: async (page) => {
      await page.goto(`${appUrl}/user/login`);
      await page.getByRole("link", { name: new RegExp(name) }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl && !url.pathname.startsWith("/user/oauth2/"));
      if (new URL(page.url()).pathname.startsWith("/user/")) return page.locator("body").innerText();
      const settings = await page.goto(`${appUrl}/user/settings`);
      return new URL(page.url()).pathname === "/user/settings" ? "" : `${settings?.status()} ${page.url()}`;
    },
    leaves: async (page) => {
      await page.goto(`${appUrl}/repo/create`);
      await page.locator('input[name="repo_name"]').fill("boats");
      await page.locator('input[name="private"]').check({ force: true });
      await page.getByRole("button", { name: /^Create repository$/i }).click();
      await page.waitForURL(`${appUrl}/kim/boats`);
    },
    // It is private, so for anybody else there is nothing at that address.
    finds: async (page) => (await page.goto(`${appUrl}/kim/boats`))?.status() === 200,
    everybody: () =>
      command("list")
        .split("\n")
        .filter((line) => /^\d/.test(line))
        .map((line) => line.split(/\s+/).slice(0, 3).join(" ")),
  };
}
