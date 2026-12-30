// The accounts that people have in an app, on the app's page: connecting it, what would be done, and the yes. The app is
// a stand-in that speaks SCIM (scim.ts); Hallkeep is the real program.

import type { Locator, Page } from "@playwright/test";
import { ask, beside, northwind, pictures } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";
import { AccountsApp, by } from "./scim.ts";

const SET_UP = "Set it up";
const TRY = "Try it and keep it";

/** Everybody has said that their address is theirs, so an app can be told of them. */
async function allHaveSaid(hallkeep: Hallkeep) {
  await hallkeep.database`INSERT INTO person_emails (id, person_id, address, verified_at)
    SELECT uuidv7(), person_id, address, now() FROM memberships ON CONFLICT DO NOTHING`;
}

const address = (page: Page) => page.getByLabel("Address", { exact: true });
const token = (page: Page) => page.getByLabel("Token", { exact: true });
const section = (page: Page) => beside(page).getByRole("region", { name: "Accounts in Patient recall" });

/** The app of the front desk: Ana, Jonas and Sam can open it. */
async function recall(hallkeep: Hallkeep, page: Page) {
  const filled = await northwind(hallkeep, page);
  await allHaveSaid(hallkeep);
  const id = filled.apps.get("patient-recall") ?? "";
  return { ...filled, id, at: `${filled.home}/apps?open=app.${id}`, path: `/apps/${id}/provisioning` };
}

test("an app is connected, shows what would be done, and does it after the yes alone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open([
    by("ana.duarte@example.com", "Ana Duarte"),
    by("jonas.weber@example.com", "J. Weber"),
    by("kiosk@example.org", "<b>Kiosk</b>"),
  ]);
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText("Nothing happens in Patient recall before you have seen it and said yes.");
  // Said before anything is connected: until somebody has said whose the workspace is, nobody's account is closed.
  await expect(here).toContainText("Hallkeep closes no account by itself before somebody has said that nobody outside Northwind Dental");
  await here.getByRole("button", { name: SET_UP }).click();
  await expect(address(page)).toBeFocused();

  // Each refusal is at its field, and nothing is kept by it.
  await here.getByRole("button", { name: TRY }).click();
  await expect(address(page)).toHaveAttribute("aria-invalid", "true");
  await address(page).fill(app.address);
  await here.getByRole("button", { name: TRY }).click();
  await expect(token(page)).toHaveAttribute("aria-invalid", "true");
  await token(page).fill("another-token");
  await here.getByRole("button", { name: TRY }).click();
  await expect(here).toContainText("The app refuses this token. Nothing was saved.");
  await expect(token(page)).toHaveAttribute("aria-invalid", "true");
  expect(await ask<{ state: string }>(page, hallkeep, "GET", path)).toMatchObject({ state: "not_connected" });

  app.token = "the-token-of-the-app";
  await token(page).fill(app.token);
  await here.getByRole("button", { name: TRY }).click();
  await expect(here.getByRole("heading", { name: "What would be done" })).toBeVisible({ timeout: 20_000 });
  const kept = await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));
  expect(kept + (await page.content())).not.toContain(app.token);

  // By name from the start, since they are few, with what the app says as text.
  await expect(here).toContainText("1 person gets a new account");
  await expect(here).toContainText("Sam Whitlock");
  await expect(here).toContainText("2 people have one already");
  await expect(here).toContainText("1 account is not known here");
  await expect(here).toContainText("<b>Kiosk</b>");
  await expect(here).toContainText("You can say yes until");
  await expect(address(page)).toHaveCount(0);
  expect(app.writes).toEqual([]);

  await here.getByRole("button", { name: "Yes, look after these 3 accounts" }).click();
  await expect(here).toContainText("Hallkeep looks after the accounts in Patient recall,");
  await expect(here).toContainText("Somebody said yes");
  await expect.poll(() => app.accounts.map((one) => one.userName)).toContain("sam.whitlock@example.com");
  await expect(here).toContainText("in Patient recall, for 3 people.", { timeout: 20_000 });
  expect(app.accounts.find((one) => one.userName.startsWith("kiosk"))?.externalId).toBeUndefined();
  await expect(beside(page)).toContainText("where the accounts in it are and the token for the accounts in it");
  app.close();
});

test("a preview that is no longer right is not agreed to, and is read again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  app.token = "the-token";
  app.hides = 1;
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token });
  await page.goto(at);
  const here = section(page);
  await here.getByRole("button", { name: "Read the accounts in Patient recall" }).click();
  await expect(here).toContainText("counts 1 account more than it shows", { timeout: 20_000 });

  // Somebody else gives the app to one more meanwhile.
  await ask(page, hallkeep, "POST", `/groups/${groups.get("front-desk")}/members`, {
    person: people.get("Tomas Lind"),
  });
  await here.getByRole("button", { name: /^Yes/ }).click();
  await expect(here.getByText("It is not what would be done any more.")).toBeFocused();
  await expect(here.getByRole("button", { name: /^Yes/ })).toHaveCount(0);
  app.hides = 0;
  await here.getByRole("button", { name: "Read them again" }).click();
  await expect(here).toContainText("4 people get a new account", { timeout: 20_000 });

  // After an hour nobody can say yes to it.
  await hallkeep.database`UPDATE provisioning_previews SET made_at = now() - interval '61 minutes'`;
  await page.reload();
  await expect(here).toContainText("That is too long ago to say yes to it.");
  await expect(here.getByRole("button", { name: /^Yes/ })).toHaveCount(0);
  expect(app.writes).toEqual([]);
  app.close();
});

test("whoever loses an account by the yes is ticked first", async ({ hallkeep, device: _, page }) => {
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  app.token = "the-token";
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token });
  // Numbers that are hard to bring about here, as of an organization with 3,000 people.
  const last = {
    id: crypto.randomUUID(),
    made_at: new Date().toISOString(),
    good_until: new Date(Date.now() + 3_600_000).toISOString(),
    asked_for: true,
    counts: {
      ...{ asks: 6, delete: 2, delete_at_once: 12, make: 2900, match: 97, change: 0, turn_off: 1 },
      ...{ fits: 0, not_told: 2, stays: 0, of_others: 0, of_nobody: 12 },
    },
    unread: 0,
    left_out: 0,
    agreed_at: null,
  };
  const asked: string[] = [];
  await page.route("**/provisioning/preview**", async (route) => {
    const url = new URL(route.request().url());
    asked.push(`${route.request().method()} ${url.search}`);
    if (!url.pathname.endsWith("/lines")) return route.fulfill({ json: { under_way: null, last } });
    const from = Number(url.searchParams.get("after") ?? 0);
    const items = Array.from({ length: 50 }, (_, i) => ({
      person: { id: crypto.randomUUID(), name: `Person ${from + i + 1}` },
      address: `person.${from + i + 1}@example.com`,
      kind: "make",
      others: [],
      step: null,
    }));
    return route.fulfill({ json: { items, next: String(from + 50) } });
  });
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText("2,900 people get a new account");
  await expect(here).toContainText("6 accounts need somebody's word, one by one");
  // Nobody is read before somebody opens their line.
  expect(asked.filter((one) => one.includes("kind"))).toEqual([]);
  await here.getByText("2,900 people get a new account").click();
  await expect(here).toContainText("Person 50");
  await expect(here).not.toContainText("Person 51");
  await here.getByRole("button", { name: "Show more" }).click();
  await expect(here).toContainText("Person 100");
  await here.getByText("12 accounts are deleted for good without another word").click();
  await expect(here).toContainText("Some of these may have to wait");

  const yes = here.getByRole("button", { name: "Yes: make 2,900, keep 97 and turn off 1" });
  asked.length = 0;
  await yes.click();
  await expect(here.getByRole("alert")).toContainText("Tick the box first");
  expect(asked.filter((one) => one.startsWith("POST"))).toEqual([]);
  await here.getByText("1 person loses their account in Patient recall").click();
  await yes.click();
  await expect.poll(() => asked.filter((one) => one.startsWith("POST")).length).toBe(1);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  app.close();
});

test("an app that stops says why, and a token goes to no address that somebody else saved", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  const other = await AccountsApp.open();
  app.token = "the-token";
  other.token = "their-token";
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token });
  app.token = "a-later-token";
  await page.goto(at);
  const here = section(page);
  await here.getByRole("button", { name: "Read the accounts in Patient recall" }).click();
  await expect(here).toContainText("The app refuses the token", { timeout: 20_000 });
  await expect(here).toContainText("Nothing is asked of Patient recall until this is put right.");
  await expect(address(page)).toHaveValue(app.address);

  await token(page).fill(app.token);
  await ask(page, hallkeep, "PATCH", path, { address: other.address, token: other.token });
  const sent: unknown[] = [];
  page.on("request", (one) => {
    if (one.method() === "PATCH" && one.url().endsWith("/provisioning")) sent.push(one.postDataJSON());
  });
  await here.getByRole("button", { name: TRY }).click();
  // Connected by somebody else, it is stopped no more, and the form is gone with what was typed.
  await expect.poll(() => sent.length).toBe(1);
  await page.waitForTimeout(1500);
  expect(other.strangers).toEqual([]);
  await expect(here).toContainText("Nobody has read yet which accounts there are");
  await expect(token(page)).toHaveCount(0);
  // The one try with the old version, which the program does not take.
  expect(sent).toHaveLength(1);
  expect(other.strangers).toEqual([]);
  expect(await ask<{ connection: object }>(page, hallkeep, "GET", path)).toMatchObject({
    connection: { address: other.address },
  });
  app.close();
  other.close();
});

test("the whole of it goes by keyboard alone on a phone", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(120_000);
  await page.setViewportSize({ width: 360, height: 780 });
  const { at } = await recall(hallkeep, page);
  const app = await AccountsApp.open([by("ana.duarte@example.com", "Ana Duarte")]);
  app.token = "the-token";
  await page.goto(at);
  const here = section(page);
  /** Goes on with Tab until that has the focus. */
  const goTo = async (what: Locator) => {
    for (let pressed = 0; pressed < 40; pressed += 1) {
      if (await what.evaluate((it) => it === document.activeElement)) return;
      await page.keyboard.press("Tab");
    }
    await expect(what).toBeFocused();
  };
  await here.getByRole("button", { name: SET_UP }).focus();
  await page.keyboard.press("Enter");
  await expect(address(page)).toBeFocused();
  await page.keyboard.type(app.address);
  await goTo(token(page));
  await page.keyboard.type(app.token);
  await page.keyboard.press("Enter");
  // The form is gone, and whoever pressed is still in this part of the page.
  await expect(token(page)).toHaveCount(0);
  await expect(here.locator(":focus")).toHaveCount(1);
  const make = here.locator("summary", { hasText: "2 people get a new account" });
  await expect(make).toBeVisible({ timeout: 20_000 });
  await goTo(make);
  await expect(here).toContainText("Sam Whitlock");
  await page.keyboard.press("Enter");
  await expect(here.getByText("Sam Whitlock")).toBeHidden();
  await goTo(here.getByRole("button", { name: "Yes, look after these 3 accounts" }));
  await page.keyboard.press("Enter");
  await expect(here).toContainText("Somebody said yes");
  await expect(here.locator(":focus")).toHaveCount(1);
  const wide = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(wide).toBeLessThanOrEqual(360);
  app.close();
});

/** What only a test of its own brings about, at the two widths, where pictures are asked for. */
async function shot(here: Locator, name: string) {
  if (process.env.SHOTS === undefined) return;
  const page = here.page();
  const size = page.viewportSize();
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await here.screenshot({ path: `shots/console-accounts-${name}-${width}.png` });
  }
  if (size !== null) await page.setViewportSize(size);
}

/** Connected, read, and with the yes to what is usual, all as another admin did it before. */
async function lookedAfter(page: Page, hallkeep: Hallkeep, path: string, app: AccountsApp, more: object = {}) {
  app.token = "the-token";
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token, ...more });
  await ask(page, hallkeep, "POST", `${path}/preview`);
  const last = async () =>
    (await ask<{ last: { id: string } | null }>(page, hallkeep, "GET", `${path}/preview`)).last?.id;
  await expect.poll(last, { timeout: 20_000 }).toBeDefined();
  await ask(page, hallkeep, "POST", `${path}/preview/${await last()}/yes`, { part: "usual" });
}

const nowOf = (page: Page, hallkeep: Hallkeep, path: string) =>
  ask<{ known: number; waiting: number; state: string }>(page, hallkeep, "GET", path);

test("that no account is closed yet is said for as long as nobody has said whose the workspace is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).known, { timeout: 20_000 }).toBe(3);
  await ask(page, hallkeep, "DELETE", `/groups/${groups.get("front-desk")}/members/${people.get("Ana Duarte")}`);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).waiting, { timeout: 20_000 }).toBe(1);
  expect(app.accounts.find((one) => one.userName.startsWith("ana"))?.active).toBe(true);
  await page.goto(at);
  await expect(section(page)).toContainText("1 account waits for somebody's word.");
  await expect(section(page)).toContainText("which stays open until somebody has answered");
  app.close();
});

test("what the app refuses to make is said with its reason, and is not called an account", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  app.makesNone = true;
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).waiting, { timeout: 30_000 }).toBe(3);
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText(
    "3 accounts could not be made or changed in Patient recall: The app does not take what it was sent about this person.",
  );
  await expect(here).not.toContainText("wait for somebody's word");
  // The API counts all three as known.
  await expect(here).toContainText("and has none to look after yet");
  await expect(here).not.toContainText("It is being done");
  await shot(here, "refused");
  // Of a list that goes on, nobody is told what the rest of it needs.
  const waiting = "**/provisioning/waiting?*";
  await page.route(waiting, async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), next: "more" } });
  });
  await page.reload();
  await expect(here).toContainText("3 accounts go no further by themselves");
  await expect(here).toContainText("At least 3 accounts could not be made");
  await page.unroute(waiting);
  await page.reload();
  // What the page says to do does it.
  app.makesNone = false;
  await here.getByRole("button", { name: "See what differs now" }).click();
  await here.getByRole("button", { name: "Yes: make 3" }).click({ timeout: 20_000 });
  await expect.poll(() => app.accounts.length, { timeout: 20_000 }).toBe(3);
  await expect(here).not.toContainText("could not be made", { timeout: 20_000 });
  app.close();
});

test("another address of a stopped app says first what is forgotten, and that stays until it is read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  const other = await AccountsApp.open();
  other.token = "their-token";
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).known, { timeout: 20_000 }).toBe(3);
  app.token = "a-later-token";
  await ask(page, hallkeep, "POST", `${path}/preview`);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).state, { timeout: 30_000 }).toBe("stopped");
  await page.goto(at);
  const here = section(page);
  const warned = here.getByText("At another address Hallkeep knows nothing any more");
  await token(page).fill("their-token");
  await expect(warned).toHaveCount(0);
  await address(page).fill(other.address);
  await expect(warned).toContainText("those of 3 people");
  await shot(here, "forgets");
  await here.getByRole("button", { name: TRY }).click();
  const stays = here.getByText("stay as they are where they are");
  await expect(stays).toBeVisible();
  await expect(here.getByRole("heading", { name: "What would be done" })).toBeVisible({ timeout: 20_000 });
  await page.reload();
  await expect(stays).toBeVisible();
  await shot(here, "stays");
  await here.getByRole("button", { name: "I have read this" }).click();
  await expect(stays).toHaveCount(0);
  await page.reload();
  await expect(here.getByRole("heading", { name: "What would be done" })).toBeVisible();
  await expect(stays).toHaveCount(0);
  app.close();
  other.close();
});

test("whoever may not manage apps sees nothing of it", async ({ hallkeep, device: _, page }) => {
  const { at } = await recall(hallkeep, page);
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const text = (await answer.text()).replaceAll('"manage_apps",', "").replaceAll(',"manage_apps"', "");
    await route.fulfill({ response: answer, body: text });
  });
  const asked: string[] = [];
  page.on("request", (one) => asked.push(one.url()));
  await page.goto(at);
  await expect(beside(page)).toContainText("Who can use it");
  await expect(section(page)).toHaveCount(0);
  expect(asked.filter((one) => one.includes("provisioning"))).toEqual([]);
});

pictures(async ({ look, apps, people, groups, page, hallkeep }) => {
  test.slow();
  await allHaveSaid(hallkeep);
  const id = apps.get("patient-recall") ?? "";
  const at = `/apps?open=app.${id}`;
  const here = section(page);
  const shown = () => here.scrollIntoViewIfNeeded();
  await look("accounts-before", at, shown);
  await look("accounts-form", at, () => here.getByRole("button", { name: SET_UP }).click());
  const app = await AccountsApp.open([
    by("ana.duarte@example.com", "Ana Duarte"),
    by("jonas.weber@example.com", "J. Weber", { externalId: "from-another-system" }),
    by("kiosk@example.org", "Kiosk at the door"),
    by("old@example.org", "Somebody of before", { active: false }),
  ]);
  app.token = "the-token";
  const path = `/apps/${id}/provisioning`;
  await ask(page, hallkeep, "POST", `/groups/${groups.get("front-desk")}/members`, {
    person: people.get("Tomas Lind"),
  });
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token });
  await ask(page, hallkeep, "POST", `${path}/preview`);
  await expect
    .poll(async () => (await ask<{ last: object | null }>(page, hallkeep, "GET", `${path}/preview`)).last, {
      timeout: 20_000,
    })
    .not.toBeNull();
  await look("accounts-preview", at, () => here.getByRole("heading", { name: "What would be done" }).scrollIntoViewIfNeeded());
  if (process.env.SHOTS !== undefined) {
    const { width } = page.viewportSize() ?? { width: 0 };
    await here.screenshot({ path: `shots/console-accounts-whole-${width}-${test.info().title.split(" ").at(-1)}.png` });
  }
  // It answers no more, which is tried again, and then with a token that it does not take.
  app.fails = 503;
  await ask(page, hallkeep, "POST", `${path}/preview`);
  await look("accounts-silent", at, async () => {
    await expect(here).toContainText("did not give its list the last time", { timeout: 20_000 });
    await shown();
  });
  app.fails = undefined;
  app.token = "a-later-token";
  await expect
    .poll(async () => (await ask<{ state: string }>(page, hallkeep, "GET", path)).state, { timeout: 60_000 })
    .toBe("stopped");
  await look("accounts-stopped", at, shown);
  app.close();
});
