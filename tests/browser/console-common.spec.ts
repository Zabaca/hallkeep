// The parts that every page is made of: what is shown once, who is signed in, what is said aloud, where the focus
// goes, and what a press lands on.

import type { BrowserContext, Locator, Page } from "@playwright/test";
import { ask, beside, held, northwind, pressedAsSoonAs } from "./console.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const spoken = (page: Page) => page.getByRole("log");
const dialog = (page: Page) => page.getByRole("alertdialog");

/** How much of it is to be seen: `toBeVisible` passes at an opacity of 0. */
const opacity = (of: Locator) =>
  of.evaluate((at) => {
    let seen = 1;
    for (let one: Element | null = at; one !== null; one = one.parentElement) {
      seen *= Number(getComputedStyle(one).opacity);
    }
    return seen;
  });

/** What is read of an app before "Who can use it" is all there, or of its front check. Its answer never comes. */
const HUNG = {
  "who has access": /\/organizations\/[^/]+\/access\?/,
  "the roles": /\/organizations\/[^/]+\/apps\/[^/]+\/roles/,
  "the front check": /\/organizations\/[^/]+\/apps\/[^/]+\/front-check$/,
};

for (const [setting, shown, waitsFor] of [
  ["Yes", "Copy the client secret now", "who has access"],
  ["Yes", "Copy the client secret now", "the roles"],
  ["No, it has none", "Copy the proxy key now", "who has access"],
  ["No, it has none", "Copy the proxy key now", "the front check"],
] as const) {
  test(`${shown}: to be seen while ${waitsFor} is still read`, async ({ hallkeep, device: _, page }) => {
    const { home } = await northwind(hallkeep, page);
    await page.route(HUNG[waitsFor], (route) => (route.request().method() === "GET" ? undefined : route.fallback()));
    await page.goto(`${home}/apps?open=new-app.any`);
    await page.getByLabel("What is it called?").fill("Rota");
    await page.getByLabel("Its address").fill("rota.example.com");
    await page.getByLabel(setting, { exact: true }).check();
    // Nobody may open it, so who may stands first, with the rest below it.
    await page.getByRole("group", { name: /Who can use it/ }).getByRole("checkbox").first().uncheck();
    await page.getByRole("button", { name: "Add the app" }).click();
    const heading = page.getByRole("heading", { name: shown });
    await expect(beside(page).locator(".skeleton").first()).toBeAttached();
    await expect(heading).toBeAttached();
    await expect.poll(() => opacity(heading)).toBe(1);
    await expect(spoken(page)).toContainText(shown);
    await page.getByRole("button", { name: "I have saved it" }).click();
    await expect(spoken(page)).toContainText(/The (client secret|proxy key) is set, and will not be shown again\./);
    await page.unrouteAll({ behavior: "ignoreErrors" });
  });
}

/** Invites Noor Haddad, with Robin's session. */
const invite = (page: Page, hallkeep: Hallkeep, role = "admin") =>
  ask(page, hallkeep, "POST", "/invitations", { address: "noor@example.com", role });

/** Noor joins in another tab of the same browser, and is who is signed in there from then on. */
async function joins(context: BrowserContext, hallkeep: Hallkeep, page: Page) {
  const tab = await context.newPage();
  await Device.in(context, tab);
  await tab.goto(await hallkeep.mailbox.invitation("noor@example.com"));
  await tab.getByLabel("Your name").fill("Noor Haddad");
  await tab.getByLabel("Your name").press("Enter");
  // An admin lands in the console, and a member among their apps.
  await expect(tab).toHaveURL(/\/(console\/northwind-dental|apps)$/);
  await tab.close();
  await page.bringToFront();
}

/** Somebody else signs in from another tab: Robin signs out there, and Noor joins. */
async function somebodyElse(context: BrowserContext, hallkeep: Hallkeep, page: Page, role?: string) {
  await invite(page, hallkeep, role);
  const tab = await context.newPage();
  await tab.goto(`${hallkeep.address}/apps`);
  await tab.getByRole("button", { name: "Sign out" }).click();
  await tab.close();
  await joins(context, hallkeep, page);
}

const groupsCalled = async (hallkeep: Hallkeep, title: string) =>
  (await hallkeep.database`SELECT 1 FROM groups WHERE title = ${title}`).length;

/** A form for a new group, filled in by Robin. */
async function typedByRobin(hallkeep: Hallkeep, page: Page) {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  const name = page.getByLabel("What people call it");
  await name.fill("Night shift");
  const add = page.getByRole("button", { name: /^Add the group/ });
  return { home, name, add };
}

test("nothing is sent once somebody else is signed in, and what was typed waits for who typed it", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home, name, add } = await typedByRobin(hallkeep, page);
  await somebodyElse(context, hallkeep, page);
  const changes: string[] = [];
  page.on("request", (one) => one.method() !== "GET" && changes.push(one.url()));

  await add.click();
  await expect(dialog(page)).toContainText("Noor Haddad is signed in now");
  await expect(dialog(page)).toContainText("Signing in again as Robin Vega loads this page anew");
  expect(changes).toEqual([]);
  expect(await groupsCalled(hallkeep, "Night shift")).toBe(0);
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await held(page, "common-somebody-else", "360-dark");

  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(name).toHaveValue("Night shift");
  await expect(beside(page).getByRole("alert")).toContainText("Not sent: somebody else is signed in now");
  await expect(beside(page).getByRole("alert")).toContainText("throws away what was filled in");
  // Coming back to the tab does not ask again. Pressing does.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await add.click();
  await expect(dialog(page)).toContainText("Noor Haddad is signed in now");
  expect(changes).toEqual([]);

  await dialog(page).getByRole("button", { name: "Sign in again as Robin Vega" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${home}/groups?open=new-group`);
  await expect(name).toHaveValue("Night shift");
  await add.click();
  await expect.poll(() => groupsCalled(hallkeep, "Night shift")).toBe(1);
});

test("where the other one has more to show before they are named, nothing goes without a word", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { name, add } = await typedByRobin(hallkeep, page);
  await somebodyElse(context, hallkeep, page);
  // Noor came in with a passkey: by a password only, they have still to show one, and are not named.
  await hallkeep.database`UPDATE organizations SET rules = '{"methods": ["password"]}'`;
  await add.click();
  await expect(dialog(page)).toContainText("Northwind Dental asks for another sign-in");
  await expect(dialog(page)).toContainText("thrown away if somebody else signs in");
  await expect(name).toHaveValue("Night shift");
  expect(await groupsCalled(hallkeep, "Night shift")).toBe(0);
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await held(page, "common-unsaid", "360-dark");
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(name).toHaveValue("Night shift");

  // They have shown it: now they are named, and what Robin typed is still there to be heard about.
  await hallkeep.database`UPDATE organizations SET rules = '{}'`;
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await expect(name).toHaveValue("Night shift");
  expect(await page.evaluate(() => JSON.stringify(sessionStorage))).toContain("Night shift");
});

test("what is shown once stays in sight when the reads are refused to who signed in", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any`);
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("Yes", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();
  const heading = page.getByRole("heading", { name: "Copy the client secret now" });
  await expect(heading).toBeVisible();
  const secret = await beside(page).locator(".secret-value code").first().innerText();
  // A member: every read of the console is refused to them.
  const refused = page.waitForResponse((answer) => answer.status() === 403);
  await somebodyElse(context, hallkeep, page, "member");
  // What was read is read again on coming back only once it is a few seconds old.
  await page.waitForTimeout(5100);
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await refused;
  await expect(dialog(page)).toContainText("copy what you pasted or ticked, and anything that is shown only once");
  await page.waitForTimeout(500);
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(beside(page).locator(".secret-value code").first()).toHaveText(secret);
});

test("who looks first opens nothing that was read for who was there, and what is on the screen stays", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const nav = (name: string) => page.getByRole("navigation", { name: "Main" }).getByRole("link", { name });
  await page.goto(`${home}/people`);
  await expect(page.getByText("Jonas Weber")).toBeVisible();
  // To another page without loading anew, and nothing is changed on the way: People is remembered.
  await nav("Apps").click();
  await page.getByRole("button", { name: "Add an app" }).or(page.getByRole("link", { name: "Add an app" })).click();
  await page.getByText("Any app with OpenID Connect").click();
  const name = page.getByLabel("What is it called?");
  await name.fill("Rota");

  await somebodyElse(context, hallkeep, page, "member");
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(name).toHaveValue("Rota");

  // To another page, which was read before: it is read again, as whoever is there, and not remembered.
  await nav("People").click();
  await expect(page.getByRole("main").getByRole("alert").first()).toBeVisible();
  for (const name of ["Jonas Weber", "Ana Duarte", "jonas.weber@example.com"]) {
    await expect(page.getByRole("main")).not.toContainText(name);
  }
});

test("who goes on as somebody else gets nothing of what was typed, and is told so first", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { name } = await typedByRobin(hallkeep, page);
  await somebodyElse(context, hallkeep, page);
  // As when they come back to the tab: nothing has to be pressed for it to show.
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await expect(dialog(page)).toContainText("All of it is thrown away if you go on as Noor Haddad.");
  await expect(name).toHaveValue("Night shift");
  await dialog(page).getByRole("button", { name: "Go on as Noor Haddad" }).click();
  await expect(page.getByRole("button", { name: "Noor Haddad" })).toBeVisible();
  await expect(name).toHaveValue("");
  await expect(dialog(page)).toHaveCount(0);
  expect(await page.evaluate(() => JSON.stringify(sessionStorage))).not.toContain("Night shift");
});

test("signing in again, after somebody else has, keeps the page and says who is there", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { name, add } = await typedByRobin(hallkeep, page);
  await invite(page, hallkeep);
  await context.clearCookies();
  await add.click();
  await expect(dialog(page)).toContainText("You are no longer signed in");
  await expect(dialog(page)).toContainText("If somebody else signs in, it is thrown away.");
  await joins(context, hallkeep, page);
  await dialog(page).getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(dialog(page)).toContainText("Noor Haddad is signed in now");
  await expect(name).toHaveValue("Night shift");
});

test("that the mail server was changed meanwhile is said to whoever types on", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const server = { host: "smtp.example.com", sender: "login@example.com", login: "hallkeep", password: "one two three" };
  await ask(page, hallkeep, "PATCH", "/mail", server);
  await page.goto(`${home}/settings?open=setting.mail`);
  const password = page.getByLabel("Password of that login");
  await password.click();
  await page.keyboard.type("four");
  const version = (await page.request.get(`${hallkeep.address}/api/v1/organizations/northwind-dental/mail`)).headers()
    .etag;
  const changed = await page.request.patch(`${hallkeep.address}/api/v1/organizations/northwind-dental/mail`, {
    headers: { origin: hallkeep.address, "if-match": version ?? "" },
    data: { host: "mail.example.com", password: "five six seven" },
  });
  expect(changed.ok(), await changed.text()).toBe(true);
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(spoken(page)).toContainText("The mail server was changed meanwhile.", { timeout: 300 });
  }).toPass();
  await expect(password).toBeFocused();
});

test("on a phone, what the keyboard goes to is not behind the line at the bottom", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.setViewportSize({ width: 360, height: 740 });
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`, { waitUntil: "networkidle" });
  await expect(page.getByRole("button", { name: "Copy as…" })).toBeVisible();
  const behind: string[] = [];
  for (let presses = 0; presses < 40; presses++) {
    await page.keyboard.press("Tab");
    const one = await page.evaluate(() => {
      const at = document.activeElement;
      const line = document.querySelector(".bar-find");
      if (at === null || line === null || line.contains(at) || at === document.body) return null;
      return at.getBoundingClientRect().bottom > line.getBoundingClientRect().top ? at.textContent : null;
    });
    if (one !== null) behind.push(one);
  }
  expect(behind).toEqual([]);
});

/** Removes what the button names, and gives the dialog's yes. */
async function remove(page: Page, trigger: string, yes: string) {
  await page.getByRole("button", { name: trigger, exact: true }).click();
  await dialog(page).getByRole("button", { name: yes, exact: true }).click();
  await expect(dialog(page)).toHaveCount(0);
}

const focused = (page: Page) => page.locator(":focus");

test("after a group or an app is removed, the focus is on the page and not on nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("bookkeeping")}`);
  await remove(page, "Remove this group", "Yes, remove Bookkeeping");
  await expect(page).toHaveURL(`${home}/groups`);
  await expect(focused(page)).toHaveAttribute("id", "main");

  await page.goto(`${home}/apps?open=app.${apps.get("nextcloud")}`);
  await beside(page).locator("details.advanced > summary").last().click();
  await page.getByRole("button", { name: /^Remove Nextcloud/ }).click();
  await dialog(page).getByRole("button", { name: /^Yes, remove/ }).click();
  await expect(page).toHaveURL(`${home}/apps`);
  await expect(page.getByRole("list", { name: "Apps", exact: true })).not.toContainText("Nextcloud");
  await expect(focused(page)).toHaveAttribute("id", "main");
});

test("the last 'show more' leaves the keyboard where it was", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  for (let i = 0; i < 60; i++) await ask(page, hallkeep, "POST", "/groups", { name: `g-${i}`, title: `Group ${i}` });
  await page.goto(`${home}/audit-log`, { waitUntil: "networkidle" });
  const more = page.getByRole("button", { name: "Show what came before" });
  await more.focus();
  await page.keyboard.press("Enter");
  await expect(more).toHaveCount(0);
  // The first of what came takes the place of the button, and not the top of the page.
  await expect(page.locator("li:focus")).toHaveCount(1);
  await page.waitForTimeout(500);
  await page.keyboard.press("Tab");
  expect(await page.evaluate(() => scrollY)).toBeGreaterThan(500);
});

test("kept once and then removed by mouse, the focus is on the page", async ({ hallkeep, device: _, page }) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`, { waitUntil: "networkidle" });
  const trigger = page.getByRole("button", { name: "Remove this group" });
  await trigger.click();
  await dialog(page).getByRole("button", { name: /^Keep/ }).click();
  await expect(trigger).toBeFocused();
  await trigger.click();
  await dialog(page).getByRole("button", { name: /^Yes/ }).click();
  await expect(focused(page)).toHaveAttribute("id", "main");
});

test("the way out of a dialog takes a fresh key at once, and one that is held down does nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  // Nothing is ever seen long enough here: what a dialog does now, it does before the moment has passed.
  await page.addInitScript(() => {
    window.IntersectionObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof IntersectionObserver;
  });
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`, { waitUntil: "networkidle" });
  const trigger = page.getByRole("button", { name: "Remove this group" });
  const way = dialog(page).getByRole("button", { name: "Keep Front desk" });
  const opened = async () => {
    await trigger.focus();
    await page.keyboard.press("Enter");
    await expect(way).toBeFocused();
  };
  for (const key of ["Enter", "Space"]) {
    await opened();
    await expect(dialog(page).getByRole("button", { name: "Yes, remove Front desk" })).toBeDisabled();
    await expect(way).not.toHaveAttribute("aria-disabled");
    await page.keyboard.press(key);
    await expect(dialog(page)).toHaveCount(0);
  }

  // A pointer that comes down before the moment is not meant for it.
  await opened();
  await way.click({ force: true });
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);

  // Nor is an Enter that was already down when it came: what follows of it says that it is held.
  await page.locator("body").focus();
  await page.keyboard.down("Enter");
  await trigger.click();
  await expect(way).toBeFocused();
  for (let times = 0; times < 5; times++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await expect(dialog(page)).toBeVisible();
});

test("after an agent is ended, the focus is on what was said of it", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "POST", "/keys", { agent: "deploy-agent", role: "admin" });
  await page.goto(`${home}/agents`);
  await page.getByText("deploy-agent").first().click();
  await page.getByRole("button", { name: "End deploy-agent" }).click();
  await dialog(page).getByRole("button", { name: "End it" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "End deploy-agent" })).toHaveCount(0);
  await expect(beside(page)).toBeFocused();
});

test("a line for what is there no more goes once that was read", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("nextcloud")}`);
  await beside(page).locator("details.advanced > summary").last().click();
  await page.getByRole("button", { name: /^Remove Nextcloud/ }).click();
  // Removed in another tab, while the question stands.
  const path = `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/${apps.get("nextcloud")}`;
  const is = await page.request.get(path);
  const gone = await page.request.delete(path, {
    headers: { origin: hallkeep.address, "if-match": is.headers().etag ?? "" },
  });
  expect(gone.ok(), await gone.text()).toBe(true);
  await dialog(page).getByRole("button", { name: /^Yes, remove/ }).click();
  await expect(dialog(page).getByRole("alert")).toBeVisible();
  await dialog(page).getByRole("button", { name: "Keep Nextcloud" }).click();
  await expect(page.getByRole("list", { name: "Apps", exact: true })).not.toContainText("Nextcloud");
});

test("the second click of a double click presses no button of the dialog that it opened", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.getByRole("button", { name: "Remove this group" }).click();
  await pressedAsSoonAs(page, "What will be lost", "Keep Front desk");
  await expect(dialog(page)).toBeVisible();
  await dialog(page).getByRole("button", { name: "Keep Front desk" }).click();
  await expect(dialog(page)).toHaveCount(0);
});

const addresses = (n: number) => Array.from({ length: n }, (_, i) => `new${i}@example.com`).join("\n");

/** From the dialog to the sign-in page and back. */
async function signsInAgain(page: Page) {
  await dialog(page).getByRole("button", { name: "Sign in again as Robin Vega" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await page.waitForURL(/\/console\//);
}

test("several to invite, none sent: every address is there after signing in again", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  const field = beside(page).locator("textarea").first();
  await field.fill(addresses(3));
  await somebodyElse(context, hallkeep, page);
  await beside(page)
    .getByRole("button", { name: /^(Send|Invite|Make)/ })
    .click();
  await signsInAgain(page);
  await expect(field).toHaveValue(addresses(3));
});

test("several invited in part when somebody else signed in: the rest waits for who typed it", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  const field = beside(page).locator("textarea").first();
  await field.fill(addresses(12));
  let asked = 0;
  let sixth = () => {};
  const reached = new Promise<void>((resolve) => {
    sixth = resolve;
  });
  let go = () => {};
  const let_go = new Promise<void>((resolve) => {
    go = resolve;
  });
  await page.route(/\/invitations$/, async (route) => {
    if (route.request().method() !== "POST" || ++asked !== 6) return route.continue();
    const response = await route.fetch();
    sixth();
    await let_go;
    await route.fulfill({ response });
  });
  await beside(page)
    .getByRole("button", { name: /^(Send|Invite|Make)/ })
    .click();
  await reached;
  await somebodyElse(context, hallkeep, page);
  go();
  await signsInAgain(page);
  await expect(field).toHaveValue(/new11@/);
  await expect(field).toHaveValue(/new6@/);
  await expect(field).not.toHaveValue(/new5@/);
});

test("a form that was opened from the page before it stays when somebody else signs in", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const made = await ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", { agent: "deploy", role: "admin" });
  await page.goto(`${home}/agents?open=agent.${made.agent.id}`);
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  const end = beside(page).getByRole("checkbox", { name: /^End the old key/ });
  await end.check();
  await somebodyElse(context, hallkeep, page, "member");
  await page.waitForTimeout(5100);
  const refused = page.waitForResponse((answer) => answer.status() === 403 && /\/agents\//.test(answer.url()));
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await refused;
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(end).toBeChecked();
});

test("a secret that was left without saving it is not shown to who signs in next", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.getByRole("button", { name: "Make a new one" }).click();
  await dialog(page).getByRole("button", { name: "Yes, make a new secret" }).click();
  const secret = page.getByRole("heading", { name: "Copy the client secret now" });
  await expect(secret).toBeVisible();
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("link", { name: "People" }).click();
  await dialog(page).getByRole("button", { name: "Go on without it" }).click();
  await expect(page).toHaveURL(`${home}/people`);
  await somebodyElse(context, hallkeep, page, "auditor");
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await nav.getByRole("link", { name: "Apps" }).click();
  await page.getByText("Wiki").first().click();
  await expect(beside(page).getByText("Client ID").first()).toBeVisible();
  await expect(secret).toHaveCount(0);
});

test("a proxy key that was left by going back in the browser is nowhere afterwards", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people`);
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Apps" }).click();
  await page.getByRole("button", { name: "Add an app" }).or(page.getByRole("link", { name: "Add an app" })).click();
  await page.getByText("Any app with OpenID Connect").click();
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("No, it has none", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();
  const shown = page.getByRole("heading", { name: "Copy the proxy key now" });
  await expect(shown).toBeVisible();
  const key = await beside(page).locator(".secret-value code").first().innerText();
  await page.goBack();
  await dialog(page).getByRole("button", { name: "Go on without it" }).click();
  await expect(shown).toHaveCount(0);
  await page.goForward();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Rota");
  await expect(beside(page).getByRole("group", { name: /^Which/ })).toBeVisible();
  await expect(shown).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText(key);
});

test("one question of who is there that gets no answer takes nothing off the page", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any`);
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("Yes", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  const secret = beside(page).locator(".secret-value code").first();
  const value = await secret.innerText();
  await somebodyElse(context, hallkeep, page, "member");
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  // From here on who is there gets no answer, and every read is still refused.
  await page.route("**/api/v1/me", (route) => route.abort());
  await page.waitForTimeout(5100);
  const refused = page.waitForResponse((answer) => answer.status() === 403);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await refused;
  await page.waitForTimeout(1000);
  await expect(secret).toHaveText(value);
});

/** Holds back the answer to a POST of `of`, which is made all the same, until it is let come. */
async function heldBack(page: Page, of: RegExp, passed = 0) {
  let left = passed;
  let made = (_: Record<string, unknown>) => {};
  const answer = new Promise<Record<string, unknown>>((resolve) => {
    made = resolve;
  });
  let open = () => {};
  const until = new Promise<void>((resolve) => {
    open = resolve;
  });
  await page.route(of, async (route) => {
    if (route.request().method() !== "POST" || left-- > 0) return route.fallback();
    const response = await route.fetch();
    made(await response.json());
    await until;
    await route.fulfill({ response });
  });
  const letCome = async () => {
    const came = page.waitForResponse((one) => one.request().method() === "POST" && of.test(one.url()));
    open();
    await (await came).finished();
    await page.waitForTimeout(500);
  };
  return { answer, letCome };
}

/** The console finds that Noor is there, and they look at the page first. */
async function looksFirst(page: Page) {
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog(page)).toContainText("Noor Haddad is signed in now", { timeout: 300 });
  }).toPass();
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await expect(dialog(page)).toHaveCount(0);
}

const main = (page: Page, name: string) => page.getByRole("navigation", { name: "Main" }).getByRole("link", { name });

/** To an app by way of another page, without loading anything anew. */
async function opens(page: Page, app: string) {
  await main(page, "People").click();
  await main(page, "Apps").click();
  await page.getByRole("list", { name: "Apps", exact: true }).getByText(app).first().click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(app);
}

const clientSecret = (answer: Record<string, unknown>) =>
  (answer.settings as { client_secret: string }).client_secret;

/** Robin asks for a new secret of the wiki, and goes back in the browser before the answer is there. */
async function leftWhileMade(hallkeep: Hallkeep, page: Page) {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps`);
  await page.getByRole("list", { name: "Apps", exact: true }).getByText("Wiki").first().click();
  const held = await heldBack(page, /\/apps\/[^/]+\/secret$/);
  await page.getByRole("button", { name: "Make a new one" }).click();
  await dialog(page).getByRole("button", { name: "Yes, make a new secret" }).click();
  const value = clientSecret(await held.answer);
  await page.goBack();
  await expect(page).toHaveURL(`${home}/apps`);
  await expect(dialog(page)).toHaveCount(0);
  return { held, value };
}

test("who comes back alone finds the new secret that they asked for", async ({ hallkeep, device: _, page }) => {
  const { held, value } = await leftWhileMade(hallkeep, page);
  await held.letCome();
  await opens(page, "Wiki");
  await expect(beside(page).locator(".secret-value code").first()).toHaveText(value);
});

test("a new client secret is kept only for who made it", async ({ hallkeep, context, device: _, page }) => {
  const { held, value } = await leftWhileMade(hallkeep, page);
  await held.letCome();
  await somebodyElse(context, hallkeep, page);
  await looksFirst(page);
  await opens(page, "Wiki");
  await expect(beside(page).getByText("Client ID").first()).toBeVisible();
  await expect(page.locator("body")).not.toContainText(value);
});

test("a new proxy key is kept only for who made it", async ({ hallkeep, context, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any`);
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("No, it has none", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();
  await page.getByRole("button", { name: "I have saved it" }).click();
  await opens(page, "Rota");
  const held = await heldBack(page, /\/front-check\/proxy-key$/);
  await page.getByRole("button", { name: "Make a new one" }).click();
  await dialog(page).getByRole("button", { name: "Yes, make a new key" }).click();
  const { proxy_key: value } = (await held.answer) as { proxy_key: string };
  await page.goBack();
  await expect(dialog(page)).toHaveCount(0);
  await somebodyElse(context, hallkeep, page);
  await looksFirst(page);
  await held.letCome();
  await opens(page, "Rota");
  await expect(beside(page).getByRole("group", { name: /^Which/ })).toBeVisible();
  await expect(page.locator("body")).not.toContainText(value);
});

test("the secret of an app that was just added is kept only for who made it", async ({
  hallkeep,
  context,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps`);
  await page.getByRole("button", { name: "Add an app" }).or(page.getByRole("link", { name: "Add an app" })).click();
  await page.getByText("Any app with OpenID Connect").click();
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("Yes", { exact: true }).check();
  const held = await heldBack(page, /\/organizations\/[^/]+\/apps$/);
  await page.getByRole("button", { name: "Add the app" }).click();
  const value = clientSecret(await held.answer);
  await page.goBack();
  await expect(page.getByLabel("What is it called?")).toHaveCount(0);
  await somebodyElse(context, hallkeep, page);
  await looksFirst(page);
  await held.letCome();
  // Who may open it would be written next: that is not sent, and is said.
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await opens(page, "Rota");
  await expect(beside(page).getByText("Client ID").first()).toBeVisible();
  await expect(page.locator("body")).not.toContainText(value);
});

/** Robin signs in again in another tab, with the passkey, and comes back to the page as it was left. */
async function robinAgain(context: BrowserContext, hallkeep: Hallkeep, device: Device, page: Page) {
  const tab = await context.newPage();
  await device.giveAll(await Device.in(context, tab));
  await tab.goto(`${hallkeep.address}/apps`);
  await tab.getByRole("button", { name: "Sign out" }).click();
  await tab.getByRole("button", { name: "Use your passkey" }).click();
  await expect(tab.getByRole("button", { name: "Sign out" })).toBeVisible();
  await tab.close();
  await page.bringToFront();
}

/** The page is come back to until it says this. */
const comesBackTo = (page: Page, said: Locator) =>
  expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(said).toBeVisible({ timeout: 300 });
  }).toPass();

const lost = (page: Page) => page.getByText(/^Lost: nobody saw/);

test("a key that comes once somebody else is there is shown to nobody, and who made it is told", async ({
  hallkeep,
  context,
  device,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "POST", "/keys", { agent: "deploy-agent", role: "auditor" });
  await page.goto(`${home}/agents`);
  await page.getByRole("list", { name: "Agents", exact: true }).getByText("deploy-agent").first().click();
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  const answered = await heldBack(page, /\/keys$/);
  await beside(page).getByRole("button", { name: "Make the key" }).click();
  const { secret } = (await answered.answer) as { secret: string };
  await somebodyElse(context, hallkeep, page);
  await looksFirst(page);
  await answered.letCome();
  await expect(page.locator("body")).not.toContainText(secret);
  await expect(lost(page)).toHaveCount(0);

  await robinAgain(context, hallkeep, device, page);
  await comesBackTo(page, lost(page));
  await expect(lost(page)).toContainText("the new key of deploy-agent. It works until it is ended");
  await expect(page.locator("body")).not.toContainText(secret);
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await held(page, "common-lost-key", "360-dark");
  await page.getByRole("button", { name: "End that key" }).click();
  await expect(lost(page)).toHaveCount(0);
  const ended = await hallkeep.database`SELECT 1 FROM keys WHERE ended_at IS NOT NULL`;
  expect(ended.length).toBe(1);
});

test("a link that comes while its maker is asked to sign in once more is not shown, and they are told", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const { id } = await ask(page, hallkeep, "POST", "/invitations", { address: "ben@example.com" });
  await page.goto(`${home}/people?open=invitation.${id}`);
  const held = await heldBack(page, /\/send-again$/);
  const make = beside(page).getByRole("button", { name: "Make a new link to hand on" });
  await make.click();
  const { link } = (await held.answer) as { link: string };
  // By a password only, Robin has still to show one.
  await hallkeep.database`UPDATE organizations SET rules = '{"methods": ["password"]}'`;
  await comesBackTo(page, page.getByRole("alertdialog", { name: /asks for another sign-in/ }));
  await dialog(page).getByRole("button", { name: "Look at this page first" }).click();
  await held.letCome();
  await expect(page.locator("body")).not.toContainText(link);
  await expect(lost(page)).toHaveCount(0);

  await hallkeep.database`UPDATE organizations SET rules = '{}'`;
  await comesBackTo(page, lost(page));
  await expect(lost(page)).toContainText("the invitation link for ben@example.com");
  await expect(page.locator("body")).not.toContainText(link);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await page.getByRole("link", { name: "Open the invitation" }).click();
  await make.click();
  await expect(beside(page).locator(".secret-value code")).toContainText("/invitation/");
  await expect(lost(page)).toHaveCount(0);
});

for (const [who, addresses, button, passed] of [
  ["one person", ["ben@example.com"], "Make the link", 0],
  ["several people", ["ben@example.com", "cara@example.com"], "Make 2 links", 1],
] as const) {
  test(`the invite form's links for ${who}, once somebody else is there, are told only to who asked`, async ({
    hallkeep,
    context,
    device: _,
    page,
  }) => {
    const { home } = await northwind(hallkeep, page);
    await page.goto(`${home}/people?open=new-person`);
    await page.getByLabel("Email address").fill(addresses.join("\n"));
    await beside(page).getByText("Advanced").click();
    await page.getByLabel("I will pass the link on myself").check();
    // With several, the first is answered while nobody else is there, and is not on the screen yet.
    const held = await heldBack(page, /\/invitations$/, passed);
    await page.getByRole("button", { name: button }).click();
    await held.answer;
    await somebodyElse(context, hallkeep, page);
    await looksFirst(page);
    await held.letCome();
    await expect(beside(page).getByRole("heading", { name: /invited/ })).toBeVisible();
    await expect(page.locator("body")).not.toContainText("/invitation/");
    await expect(beside(page).getByText(`Nobody saw the link for ${addresses[0]}.`)).toBeVisible();
    await expect(lost(page)).toHaveCount(0);

    await beside(page).getByRole("button", { name: "Make a new link" }).first().click();
    await dialog(page).getByRole("button", { name: "Sign in again as Robin Vega" }).click();
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(lost(page)).toHaveCount(addresses.length);
    for (const address of addresses) await expect(lost(page).filter({ hasText: address })).toHaveCount(1);
  });
}
