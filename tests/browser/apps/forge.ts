// Gitea and Forgejo, which are alike: connected by the form in their administration.

import { type Browser, expect, type Page, test } from "@playwright/test";
import {
  addApp,
  answers,
  appUrl,
  browserSettings,
  compose,
  hk,
  insideAs,
  invite,
  keptOut,
  passkey,
  type Person,
  setUpHallkeep,
} from "./common.ts";

export interface Forge {
  /** The program in its container, such as gitea. */
  program: string;
  /** The page with the form for a new authentication source. */
  newSource: string;
  /** Fills the form in with the template's settings. */
  fill: (page: Page, settings: Record<string, string>, more: string[]) => Promise<void>;
  /** The names of the template's settings for the admin group. */
  groupFields: string[];
  /** What the last admin who is not in the group gets. Either way they keep the role. */
  lastAdmin: "quiet" | "error page";
}

const password = "seven-green-boats-4711";

export function tryForge(forge: Forge) {
  test.describe.configure({ mode: "serial" });
  test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 30_000 });

  let owner: Person;
  let sam: Person;
  let settings: Record<string, string>;
  let admin: Page;

  test.afterAll(({ browserName: _ }, info) => {
    if (info.errors.length === 0) return;
    console.log(compose("logs", "--tail", "60", "app", "hallkeep"));
  });

  const command = (...words: string[]) => insideAs("git", "app", forge.program, ...words);

  /** The users of the app, as its own command lists them. */
  const users = () => command("admin", "user", "list");
  const isAdmin = (name: string) => {
    const line = users().split("\n").find((one) => one.split(/\s+/)[1] === name);
    if (!line) throw new Error(`no user ${name} in\n${users()}`);
    return line.split(/\s+/)[4] === "true";
  };

  async function signInLocally(page: Page) {
    await page.context().clearCookies();
    await page.goto(`${appUrl}/user/login`);
    await page.getByRole("textbox", { name: /Username or Email/i }).fill("local-admin");
    await page.getByLabel("Password", { exact: false }).first().fill(password);
    await page.getByRole("button", { name: /^Sign in$/i }).click();
    await expect(page).toHaveTitle(/local-admin|Dashboard/);
  }

  /** From the app's sign-in page through Hallkeep and back. */
  async function signIn(person: Person) {
    await person.page.context().clearCookies({ domain: new URL(appUrl).hostname });
    await person.page.goto(`${appUrl}/user/login`);
    await person.page.getByRole("link", { name: /hallkeep/i }).click();
  }

  test("the app is added to Hallkeep, and Hallkeep to the app, by the template", async ({ browser }) => {
    test.setTimeout(20 * 60_000);
    owner = await setUpHallkeep(browser);
    ({ settings } = addApp(owner));
    process.env.SET_USERNAME = settings.USERNAME;
    compose("up", "--detach", "--quiet-pull", "app");
    const context = await browser.newContext(browserSettings);
    admin = await context.newPage();
    await answers(admin);
    await expect.poll(() => command("admin", "user", "create", "--admin", "--username", "local-admin",
      "--password", password, "--email", "admin@example.com", "--must-change-password=false"),
    ).toContain("successfully");
    await signInLocally(admin);
    await admin.goto(`${appUrl}${forge.newSource}`);
    await forge.fill(admin, settings, []);
    await expect(admin.locator("body")).toContainText(/added/i);
  });

  test("the owner signs in through Hallkeep for the first time", async () => {
    await owner.context.clearCookies();
    await signIn(owner);
    await passkey(owner.page);
    // Without ENABLE_AUTO_REGISTRATION, which the template has as optional, the app asks first.
    await expect(owner.page).toHaveURL(`${appUrl}/user/link_account`);
    await owner.page.getByRole("button", { name: "Complete Account" }).click();
    await expect.poll(users).toMatch(/\brobin\s+robin@example\.com/);
  });

  test("somebody who was not chosen is kept out", async ({ browser }) => {
    sam = await invite(browser, "sam@example.com", "Sam Ito");
    await signIn(sam);
    await keptOut(sam.page);
    expect(users()).not.toContain("sam@example.com");
  });

  test("the admin group makes and unmakes admins at each sign-in", async () => {
    hk("group", "add", "git-admins", "--title", "Git admins");
    hk("group", "add-member", "git-admins", "--person", owner.email);
    await signInLocally(admin);
    await admin.goto(`${appUrl}/-/admin/auths/1`);
    if ((await admin.getByText("OAuth2").count()) === 0) await admin.goto(`${appUrl}/admin/auths/1`);
    const [claim, value] = forge.groupFields;
    await admin.getByLabel(claim!).fill(settings[claim!]!);
    await admin.getByLabel(value!).fill(settings[value!]!);
    await admin.getByRole("button", { name: /Update Authentication/i }).click();
    await signIn(owner);
    await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/`));
    await expect.poll(() => isAdmin("robin")).toBe(true);
    hk("group", "remove-member", "git-admins", "--person", owner.email);
    await signIn(owner);
    await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/`));
    await expect.poll(() => isAdmin("robin")).toBe(false);
  });

  test("an admin gets back in with their password when Hallkeep is down", async () => {
    compose("stop", "hallkeep");
    await signInLocally(admin);
    await admin.goto(`${appUrl}/${forge.program === "gitea" ? "-/admin" : "admin"}/auths`);
    await expect(admin.locator("body")).toContainText("hallkeep");
    compose("start", "hallkeep");
  });

  test("the last admin, when not in the admin group", async () => {
    hk("group", "add-member", "git-admins", "--person", owner.email);
    await signIn(owner);
    await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/`));
    await expect.poll(() => isAdmin("robin")).toBe(true);
    command("admin", "user", "delete", "--username", "local-admin");
    hk("group", "remove-member", "git-admins", "--person", owner.email);
    await signIn(owner);
    if (forge.lastAdmin === "quiet") {
      await expect(owner.page).toHaveURL(new RegExp(`^${appUrl}/`));
      expect(isAdmin("robin")).toBe(true);
    } else {
      // An error page, though the session was made before it: they are signed in, and an admin still.
      await expect(owner.page).toHaveTitle(/Internal server error/i);
      await owner.page.goto(`${appUrl}/user/settings`);
      await expect(owner.page).toHaveURL(`${appUrl}/user/settings`);
      expect(isAdmin("robin")).toBe(true);
    }
  });
}
