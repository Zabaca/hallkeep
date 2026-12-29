// GitLab keeps the id that it is told with each person, under the name of the provider, which stays the same. Without
// omniauth_auto_link_user it takes nobody for somebody else by their address, so the id alone has to be right.

import { type Browser, expect, type Page } from "@playwright/test";
import { appUrl, browserSettings } from "../common.ts";
import { gitlabRb, password, startsWith } from "../gitlab.ts";
import { api, filled, type Moved } from "./moved.ts";

const project = "boats-of-kim";

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  const isRoot = async () => (await api(admin, "GET", "/api/v4/user").catch(() => null))?.body?.username === "root";
  return {
    known: "hashed_user_id",
    back: `${appUrl}/users/auth/openid_connect/callback`,
    connect: async (connection) => {
      const settings = {
        ...filled("gitlab", connection),
        label: "Company login",
        omniauth_allow_single_sign_on: "['openid_connect']",
        omniauth_block_auto_created_users: "false",
      };
      await startsWith(admin, gitlabRb(settings));
      // The session from before a new start is still good, and then the sign-in page is not shown.
      if (await isRoot()) return;
      await admin.getByLabel(/Username or primary email/i).fill("root");
      await admin.locator('input[type="password"]').fill(password);
      await admin.getByRole("button", { name: "Sign in", exact: true }).click();
      await expect.poll(isRoot).toBe(true);
    },
    signIn: async (page: Page) => {
      await page.goto(`${appUrl}/users/sign_in`);
      await page.getByRole("button", { name: "Company login" }).click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl && !url.pathname.startsWith("/users/auth"));
      await page.waitForLoadState("load");
      const { status } = await api(page, "GET", "/api/v4/user");
      return status === 200 ? "" : page.locator("body").innerText();
    },
    leaves: async (page) => {
      const token = await page.locator('meta[name="csrf-token"]').getAttribute("content");
      const made = await api(page, "POST", "/api/v4/projects", { name: project }, { "x-csrf-token": token });
      expect(made.status).toBe(201);
    },
    finds: async (page) => {
      const { body } = await api(page, "GET", "/api/v4/projects?owned=true");
      return body.some((one: { path: string }) => one.path === project);
    },
    everybody: async () => {
      const { body } = await api(admin, "GET", "/api/v4/users?per_page=100");
      return body.map((one: { id: number; email: string }) => `${one.id} ${one.email}`).sort();
    },
  };
};
