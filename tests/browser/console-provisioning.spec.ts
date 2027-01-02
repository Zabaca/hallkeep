// The accounts that people have in an app, on the app's page: connecting it, what would be done, and the yes. The app is
// a stand-in that speaks SCIM (scim.ts); Hallkeep is the real program.

import type { Locator, Page } from "@playwright/test";
import { ask, beside, northwind, pictures, pressedAsSoonAs, pressedTwice } from "./console.ts";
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
  await expect(address(page)).toBeHidden();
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
      ...{ fits: 0, address_taken: 0, not_told: 2, stays: 0, of_others: 0, of_nobody: 12 },
    },
    said_not_theirs: {
      ...{ asks: 0, delete: 0, delete_at_once: 0, make: 0, match: 31, change: 0, turn_off: 0 },
      ...{ fits: 0, address_taken: 0, not_told: 0, stays: 0, of_others: 0, of_nobody: 0 },
    },
    unread: 0,
    left_out: 0,
    agreed_at: null,
  };
  const asked: string[] = [];
  await page.route("**/provisioning/preview**", async (route) => {
    const url = new URL(route.request().url());
    asked.push(`${route.request().method()} ${url.search}`);
    if (!url.pathname.endsWith("/lines")) return route.fulfill({ json: { under_way: null, ended: null, last } });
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

test("a look in trouble is tried now when somebody asks, and one that was given up says so", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  app.token = "the-token";
  await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token });
  const since = new Date().toISOString();
  const kinds = ["asks", "delete", "delete_at_once", "make", "match", "change", "turn_off", "fits"];
  const none = Object.fromEntries(
    [...kinds, "address_taken", "not_told", "stays", "of_others", "of_nobody"].map((kind) => [kind, 0]),
  );
  const last = {
    id: crypto.randomUUID(),
    made_at: since,
    good_until: new Date(Date.now() + 3_600_000).toISOString(),
    asked_for: true,
    counts: { ...none, not_told: 1 },
    said_not_theirs: none,
    unread: 0,
    left_out: 0,
    agreed_at: null,
  };
  const trouble = "The app did not answer.";
  const inTrouble = { under_way: { since, trouble }, ended: null, last: null };
  const over = { under_way: null, ended: { at: since, why: trouble }, last: null };
  const theirs = { id: "7", name: "Mia Chen", user_name: "mia.old@example.com", addresses: [], open: true };
  const line = {
    person: { id: crypto.randomUUID(), name: "Mia Chen" },
    address: "mia.new@example.com",
    kind: "not_told",
    others: [],
    said_not_theirs: false,
    step: { account: theirs, changes: [], strange: [], why: null, trouble: null },
  };
  let now: object = inTrouble;
  let asked = 0;
  await page.route("**/provisioning/preview**", async (route) => {
    const isLines = new URL(route.request().url()).pathname.endsWith("/lines");
    if (route.request().method() === "POST") {
      asked += 1;
      now = { ...inTrouble, under_way: { since, trouble: null } };
    }
    return route.fulfill({ json: isLines ? { items: [line], next: null } : now });
  });
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText(trouble);
  await here.getByRole("button", { name: "Try it now" }).click();
  await expect.poll(() => asked).toBe(1);
  await expect(here.getByRole("button", { name: "Try it now" })).toHaveCount(0);

  now = over;
  await page.reload();
  await expect(here.getByRole("status").filter({ hasText: trouble })).toBeVisible();
  await expect(here.getByRole("button", { name: "Read the accounts in Patient recall" })).toBeVisible();
  if (process.env.SHOTS !== undefined) await here.screenshot({ path: "shots/console-accounts-given-up.png" });

  // An account of somebody whose address is not shown any more stays, and the page has it.
  now = { ...over, ended: null, last };
  await page.reload();
  await expect(here).toContainText("1 person has yet to show their address");
  await expect(here).toContainText("one that they have stays as it was");
  await expect(here).toContainText("mia.old@example.com");
  if (process.env.SHOTS !== undefined) await here.screenshot({ path: "shots/console-accounts-stays.png" });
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
  await expect(token(page)).toBeHidden();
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
  await expect(token(page)).toBeHidden();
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
  ask<{ known: number; waiting: number; being_done: number; state: string }>(page, hallkeep, "GET", path);

/** A question that has just taken the place of another takes no press yet, which a second click would be. */
const inViewForAMoment = (page: Page) => page.waitForTimeout(700);

const question = (page: Page) => section(page).getByRole("heading", { level: 4 });

test("whoever is asked about is answered one by one, with both sides beside it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const also = (address: string) => ({ emails: [{ value: address }, { value: "desk@example.org" }] });
  const app = await AccountsApp.open([
    by("ana.duarte@example.com", "Ana D.", also("ana.duarte@example.com")),
    by("jonas.weber@example.com", "J. Weber", { externalId: "from-another-system" }),
  ]);
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText("1 of 2");
  await here.getByRole("heading", { level: 4 }).waitFor();
  const ana = "Is this Ana Duarte's account in Patient recall?";
  if ((await question(page).textContent()) !== ana) {
    await here.getByRole("button", { name: "Next question" }).click();
    await expect(question(page)).toBeFocused();
  }
  await expect(question(page)).toHaveText(ana);
  await expect(here).toContainText("desk@example.org not known as Ana Duarte's");
  await expect(here).toContainText("Ana D.");
  await inViewForAMoment(page);
  await here.getByRole("button", { name: "Yes, it is Ana Duarte's" }).click();
  await expect(here).toContainText("The yes about Ana Duarte's account is kept.");
  await expect(question(page)).toBeFocused();
  // What a yes would mean is known once somebody has looked at it, and stands here then without a press.
  await expect(question(page)).toHaveText("Another system looks after this account. Is it Jonas Weber's?", {
    timeout: 15_000,
  });
  await expect(here).toContainText("from-another-system");
  const jonas = app.accounts.find((one) => one.userName.startsWith("jonas"));
  expect(jonas?.externalId).toBe("from-another-system");
  await inViewForAMoment(page);
  await here.getByRole("button", { name: "Yes, it is Jonas Weber's, look after it from here" }).click();
  await expect(here).toContainText("Nobody waits any more.");
  await expect.poll(() => jonas?.externalId, { timeout: 20_000 }).not.toBe("from-another-system");
  app.close();
});

test("an account that is not theirs is said to be so, and stays as it is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, people } = await recall(hallkeep, page);
  const also = (address: string) => ({ emails: [{ value: address }, { value: "desk@example.org" }] });
  const app = await AccountsApp.open([
    by("ana.duarte@example.com", "The front desk", also("ana.duarte@example.com")),
    by("jonas.weber@example.com", "J. Weber", { externalId: "from-another-system" }),
  ]);
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await here.getByRole("heading", { level: 4 }).waitFor();
  if (!(await question(page).textContent())?.includes("Ana Duarte")) {
    await here.getByRole("button", { name: "Next question" }).click();
  }
  await expect(question(page)).toContainText("Ana Duarte");
  // Sam has none yet, and gets one by the yes from before.
  const names = () => app.accounts.map((one) => one.userName).sort();
  const three = ["ana.duarte@example.com", "jonas.weber@example.com", "sam.whitlock@example.com"];
  await expect.poll(names, { timeout: 20_000 }).toEqual(three);
  const writes = app.writes.length;
  await inViewForAMoment(page);
  await here.getByRole("button", { name: "It is not theirs" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("The account stays in Patient recall as it is, also when Ana Duarte leaves.");
  await expect(dialog).toContainText("No other account is made for Ana Duarte as long as this one has their address.");
  await expect(dialog).toContainText("Nothing is done in Patient recall.");
  await expect(dialog).not.toContainText("What will be lost");
  if (process.env.SHOTS !== undefined) await page.screenshot({ path: "shots/console-accounts-not-theirs.png" });
  await dialog.getByRole("button", { name: "Yes, it is not Ana Duarte's" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(here).toContainText("It is kept that this is not Ana Duarte's account.");
  await expect(question(page)).toContainText("Jonas Weber's");
  await expect(question(page)).toBeFocused();
  // Nobody is asked about it again, and what it means for them stands in the next look.
  await here.getByRole("button", { name: "See what differs now" }).click();
  await expect(here).toContainText("1 person's address is taken by an account that is not theirs", { timeout: 20_000 });
  await expect(here).toContainText("Give the account its own address in Patient recall, or the person another one here.");
  await expect(here).toContainText("1 of 1");
  expect(app.writes.slice(writes)).toEqual([]);
  expect(names()).toEqual(three);
  const anas = app.accounts.find((one) => one.userName.startsWith("ana"));
  expect(anas?.active).toBe(true);
  // Something new points to her by now. Whoever would say yes reads first what somebody had said.
  if (anas !== undefined) anas.externalId = people.get("Ana Duarte");
  await expect(here).not.toContainText("Somebody had said");
  await here.getByRole("button", { name: "Read them again" }).click();
  const had = here.getByText("Somebody had said that this is not Ana Duarte's account.");
  await expect(had).toContainText("A yes to it takes that back.", { timeout: 20_000 });
  app.close();
});

test("several that are alike take one yes, once each was ticked", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const also = (address: string) => ({ emails: [{ value: address }, { value: `x.${address}` }] });
  const names = ["ana.duarte", "jonas.weber", "sam.whitlock"];
  const app = await AccountsApp.open(
    names.map((name) => by(`${name}@example.com`, name, also(`${name}@example.com`))),
  );
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await here.getByText("2 more are like this one").click();
  const ticks = here.getByRole("checkbox");
  await expect(ticks).toHaveCount(2);
  for (const one of await ticks.all()) await expect(one).not.toBeChecked();
  const sent: { accounts: unknown[] }[] = [];
  page.on("request", (one) => {
    if (one.url().endsWith("/waiting/yes")) sent.push(one.postDataJSON());
  });
  await here.getByRole("button", { name: "Yes to those that are ticked" }).click();
  await expect(here.getByRole("alert")).toContainText("Tick at least one");
  expect(sent).toEqual([]);
  await here.getByRole("button", { name: "Tick all" }).click();
  await here.getByRole("button", { name: "Yes, these 2 accounts are theirs" }).click();
  await expect(here).toContainText("The yes to these 2 accounts is kept.");
  expect(sent[0]?.accounts).toHaveLength(2);
  await expect(here).toContainText("1 of 1");
  app.close();
});

test("whoever loses the app is asked about until the workspace is said to be the organization's own", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(150_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(() => app.accounts.length, { timeout: 20_000 }).toBe(3);
  const known = async () => (await ask<{ known: number }>(page, hallkeep, "GET", path)).known;
  await expect.poll(known, { timeout: 20_000 }).toBe(3);
  const leaves = (name: string) =>
    ask(page, hallkeep, "DELETE", `/groups/${groups.get("front-desk")}/members/${people.get(name)}`);
  const isOn = (name: string) => app.accounts.find((one) => one.userName.startsWith(name))?.active;
  await leaves("Sam Whitlock");
  const waits = async () => (await ask<{ waiting: number }>(page, hallkeep, "GET", path)).waiting;
  await expect.poll(waits, { timeout: 20_000 }).toBe(1);

  await page.goto(at);
  const here = section(page);
  await expect(question(page)).toHaveText("Turn off Sam Whitlock's account in Patient recall?");
  await expect(here).toContainText(/Sam Whitlock lost Patient recall today at .*, with the group Front desk\./);
  await expect(here).toContainText("Robin Vega did that.");
  await here.getByRole("button", { name: "Yes, turn it off" }).click();
  await expect.poll(() => isOn("sam"), { timeout: 20_000 }).toBe(false);

  // The number is that of now: somebody else lost it while the dialog was open.
  await here.getByRole("button", { name: "Nobody else uses it" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).not.toContainText("that waits until now");
  await leaves("Jonas Weber");
  await expect.poll(waits, { timeout: 20_000 }).toBe(1);
  await dialog.getByRole("button", { name: "Yes, only Northwind Dental uses it" }).click();
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(dialog).toContainText("Up to 1 account that waits until now is turned off.");
  expect(isOn("jonas")).toBe(true);
  await dialog.getByRole("button", { name: "Yes, only Northwind Dental uses it" }).click();
  await expect(here).toContainText("is turned off without asking");
  await expect.poll(() => isOn("jonas"), { timeout: 20_000 }).toBe(false);
  await here.getByRole("button", { name: "Ask about each again" }).click();
  await expect(here.getByRole("button", { name: "Nobody else uses it" })).toBeVisible();
  app.close();
});

test("the second click of a double click is no yes to the next question", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).known, { timeout: 20_000 }).toBe(3);
  for (const name of ["Ana Duarte", "Jonas Weber", "Sam Whitlock"]) {
    await ask(page, hallkeep, "DELETE", `/groups/${groups.get("front-desk")}/members/${people.get(name)}`);
  }
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).waiting, { timeout: 30_000 }).toBe(3);
  await page.setViewportSize({ width: 1440, height: 2000 });
  await page.goto(at);
  const here = section(page);
  const yes = here.getByRole("button", { name: "Yes, turn it off" });
  await yes.click();
  await expect(here).toContainText("1 of 2");
  // From here on the line on what was said stands there, so nothing moves with the next yes.
  await inViewForAMoment(page);
  const sent: string[] = [];
  page.on("request", (one) => {
    if (one.url().endsWith("/waiting/yes")) sent.push(one.postData() ?? "");
  });
  await pressedTwice(page, yes, 30, 20);
  // One that is held down since before counts as little when it is let go.
  await page.mouse.down();
  await page.waitForTimeout(700);
  await page.mouse.up();
  await page.waitForTimeout(300);
  expect(sent).toHaveLength(1);
  // A press of its own does, also one that a program makes, as a screen reader does.
  await yes.evaluate((one: HTMLElement) => one.click());
  await expect(here).toContainText("Nobody waits any more.");
  expect(sent).toHaveLength(2);
  app.close();
});

test("whoever has not shown their address is said on the page, and is no question", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  await hallkeep.database`UPDATE person_emails SET verified_at = NULL
    WHERE person_id = (SELECT person_id FROM memberships WHERE name = 'Sam Whitlock')`;
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await expect(here).toContainText("Patient recall is not told of 1 person yet: they have not shown here", { timeout: 30_000 });
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).known, { timeout: 20_000 }).toBe(2);
  expect(await nowOf(page, hallkeep, path)).toMatchObject({ waiting: 0 });
  await expect(here.getByRole("heading", { name: "What waits for somebody's word" })).toBeHidden();
  app.close();
});

test("an account that fits two people is not said to be known as either's", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const addresses = ["ana.duarte@example.com", "desk@example.org", "sam.whitlock@example.com"];
  const emails = addresses.map((value) => ({ value }));
  const app = await AccountsApp.open([by("ana.duarte@example.com", "Ana Duarte", { emails })]);
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await expect(question(page)).toHaveText(/^This account fits both .+ and .+\. Is it (Ana Duarte|Sam Whitlock)'s\?$/, {
    timeout: 15_000,
  });
  const [, whose = ""] = (await question(page).innerText()).match(/Is it (.+)'s\?/) ?? [];
  const other = whose === "Ana Duarte" ? "Sam Whitlock" : "Ana Duarte";
  await expect(here).toContainText(`desk@example.org not ${whose}'s address here`);
  await expect(here).toContainText(`@example.com not ${whose}'s address here, it is ${other}'s`);
  await expect(here.getByRole("button", { name: `Yes, it is ${whose}'s` })).toBeVisible();
  app.close();
});

test("what is agreed to is what was read, also when the accounts are read again meanwhile", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  let last: { id: string; who: string; kind: string } = { id: "", who: "", kind: "" };
  const shows = (n: number, who: string, kind: string) => {
    last = { id: `01a2c000-0000-7000-8000-00000000000${n}`, who, kind };
  };
  await page.route(`**${path}/preview`, async (route) => {
    const answer = await route.fetch();
    const json = await answer.json();
    const counts = Object.fromEntries(Object.keys(json.last.counts).map((kind) => [kind, 0]));
    const agreed_at = null;
    const now = { ...json.last, id: last.id, asked_for: true, agreed_at, counts: { ...counts, [last.kind]: 1 } };
    await route.fulfill({ response: answer, json: { last: now, under_way: null, ended: null } });
  });
  await page.route(`**${path}/preview/*/lines?**`, (route) => {
    const person = { id: people.get(last.who), name: last.who };
    const line = { person, address: "one@example.com", kind: last.kind, others: [], step: null };
    return route.fulfill({ json: { items: [line], next: null } });
  });
  const sent: string[] = [];
  await page.route(`**${path}/preview/*/yes`, (route) => {
    sent.push(route.request().url());
    return route.fulfill({ status: 409, json: { code: "preview_outdated", title: "Old", detail: "" } });
  });
  // As when somebody comes back from the app's tab. What was read in the last 5 seconds is not read again.
  const comesBack = async () => {
    await page.waitForTimeout(5_500);
    await page.evaluate("window.dispatchEvent(new Event('focus'))");
  };
  const here = section(page);

  shows(1, "Jonas Weber", "delete");
  await page.goto(at);
  await here.getByRole("button", { name: "Delete 1 account for good" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Jonas Weber, one@example.com");
  await expect(dialog).toContainText("Whatever is in it goes with it");
  shows(2, "Sam Whitlock", "delete");
  await comesBack();
  await expect(dialog).toHaveCount(0, { timeout: 15_000 });
  const gone = here.getByText("the question about it was closed. Nothing was deleted by it.");
  await expect(gone).toBeFocused();
  // The other one does not take its place under the pointer.
  await expect(here.getByText("would be deleted for good")).toHaveCount(0);
  await expect(here.getByRole("button", { name: /^Delete/ })).toHaveCount(0);
  await here.getByRole("button", { name: "See what would be done now" }).click();
  await here.getByRole("button", { name: "Delete 1 account for good" }).click();
  await expect(dialog).toContainText("Sam Whitlock");
  await dialog.getByRole("button", { name: "Delete nothing" }).click();

  // The same for the yes to the rest, with its tick.
  shows(3, "Ana Duarte", "turn_off");
  await comesBack();
  await here.getByRole("button", { name: "See what would be done now" }).click({ timeout: 15_000 });
  await here.getByText("1 person loses their account in Patient recall").click();
  await expect(here.getByRole("checkbox")).toBeChecked();
  shows(4, "Sam Whitlock", "turn_off");
  await comesBack();
  await expect(here).toContainText("The accounts were read again meanwhile", { timeout: 15_000 });
  await expect(here.getByRole("button", { name: /^Yes/ })).toHaveCount(0);
  await here.getByRole("button", { name: "See what would be done now" }).click();
  await expect(here).toContainText("Sam Whitlock");
  await expect(here.getByRole("checkbox")).not.toBeChecked();
  expect(sent).toEqual([]);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  app.close();
});

test("a question that changes under the reader takes no yes, and who may say it is named", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { at, path, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  const account = (id: string, name: string) => ({
    ...{ id, external_id: null, name, user_name: name, addresses: [], open: true },
  });
  const one = (name: string, read: string, more: object = {}) => ({
    person: { id: people.get(name), name },
    ...{ address: null, since: new Date().toISOString(), answer: "delete", alone: false, may_answer: true },
    may_say_not_theirs: true,
    ...{ needs_role: "admin", had_by: null, others: [], lost: null, read },
    step: { account: account(read, name), changes: [], strange: [], why: null, trouble: null },
    ...more,
  });
  // What the app has refused stands first in the list, and is none of the questions.
  const refused = one("Sam Whitlock", "third", {
    answer: null,
    step: { account: null, changes: [], strange: [], why: null, trouble: "No seat is left." },
  });
  let items = [refused, one("Ana Duarte", "first"), one("Jonas Weber", "second")];
  await page.route("**/provisioning/waiting?**", (route) => route.fulfill({ json: { items, next: null } }));
  await page.route(`**${path}`, async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), waiting: items.length } });
  });
  const sent: string[] = [];
  await page.route("**/provisioning/waiting/yes", (route) => {
    sent.push(route.request().postData() ?? "");
    return route.fulfill({ json: { agreed: 1 } });
  });
  await page.goto(at);
  const here = section(page);
  await expect(question(page)).toHaveText("Delete Ana Duarte's account in Patient recall for good?");
  await expect(here).toContainText("nothing brings it back");
  await expect(here).toContainText("1 of 2");
  await expect(here).toContainText("1 account could not be made or changed in Patient recall: No seat is left.");
  await expect(here.getByText(/more (is|are) like this one/)).toHaveCount(0);

  // Somebody else has answered it, and the list is read again: the one that is read stays, and cannot be said yes to.
  items = [one("Jonas Weber", "second", { may_answer: false, may_say_not_theirs: false, needs_role: "owner" })];
  await expect(here).toContainText("This is not what is asked any more", { timeout: 20_000 });
  await expect(question(page)).toHaveText("Delete Ana Duarte's account in Patient recall for good?");
  await expect(here.getByRole("button", { name: "Yes, delete it for good" })).toHaveCount(0);
  await here.getByRole("button", { name: "Go on with what is asked now" }).click();
  await expect(question(page)).toHaveText("Delete Jonas Weber's account in Patient recall for good?");
  await expect(here).toContainText(/Only an owner can say this\. Owners: (Person )?Robin Vega/);
  await expect(here.getByRole("button", { name: /^Yes|not theirs/ })).toHaveCount(0);
  expect(sent).toEqual([]);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  app.close();
});

test("the word that an account is not theirs is about the one that was read, and a double click says it once", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  const one = (name: string, read: string) => ({
    person: { id: people.get(name), name },
    ...{ address: null, since: new Date().toISOString(), answer: null, alone: false, may_answer: false },
    ...{ may_say_not_theirs: true, needs_role: "admin", had_by: null, others: [], lost: null, read },
    step: {
      account: { id: read, external_id: null, name, user_name: name, addresses: [], open: true },
      ...{ changes: [], strange: [], why: null, trouble: null },
    },
  });
  const [ana, jonas, sam] = [one("Ana Duarte", "1"), one("Jonas Weber", "2"), one("Sam Whitlock", "3")];
  let items = [ana, jonas, sam];
  await page.route("**/provisioning/waiting?**", (route) => route.fulfill({ json: { items, next: null } }));
  await page.route(`**${path}`, async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), waiting: items.length } });
  });
  const sent: string[] = [];
  await page.route("**/provisioning/waiting/not-theirs", async (route) => {
    const { read } = route.request().postDataJSON();
    sent.push(read);
    items = items.filter((other) => other.read !== read);
    await route.fulfill({ json: {} });
  });
  await page.setViewportSize({ width: 1440, height: 2000 });
  await page.goto(at);
  const here = section(page);
  const trigger = here.getByRole("button", { name: "It is not theirs" });
  const dialog = page.getByRole("alertdialog");
  await expect(question(page)).toContainText("Ana Duarte's");
  await trigger.click();
  await expect(dialog).toContainText("Is this not Ana Duarte's account?");

  // Somebody else has answered it. The next one does not come into the dialog that is open.
  items = [jonas, sam];
  await expect(dialog).toHaveCount(0, { timeout: 20_000 });
  const gone = here.getByText("nothing was said of the account");
  await expect(gone).toBeFocused();
  await expect(gone).toContainText("This is not what is asked any more");
  await expect(question(page)).toContainText("Ana Duarte's");
  await expect(trigger).toHaveCount(0);
  expect(sent).toEqual([]);

  // Both clicks of a double click on the yes, and one more where the next question has the same button by then.
  await here.getByRole("button", { name: "Go on with what is asked now" }).click();
  await expect(question(page)).toContainText("Jonas Weber's");
  await inViewForAMoment(page);
  await trigger.click();
  await dialog.getByRole("button", { name: "Yes, it is not Jonas Weber's" }).dblclick();
  await pressedAsSoonAs(page, "Sam Whitlock's account in Patient recall", "It is not theirs");
  await page.waitForTimeout(300);
  await expect(dialog).toHaveCount(0);
  expect(sent).toEqual(["2"]);
  // Pressed anew it opens, about this one.
  await inViewForAMoment(page);
  await trigger.click();
  await expect(dialog).toContainText("Is this not Sam Whitlock's account?");
  // It is kept, and the answer is lost. Nobody is told that nothing was said.
  await page.unroute("**/provisioning/waiting/not-theirs");
  await page.route("**/provisioning/waiting/not-theirs", async (route) => {
    items = [];
    await route.abort("connectionreset");
  });
  await dialog.getByRole("button", { name: "Yes, it is not Sam Whitlock's" }).click();
  await expect(dialog).toHaveCount(0, { timeout: 20_000 });
  const unsure = here.getByText("so that may be kept or not");
  await expect(unsure).toBeFocused();
  await expect(here).not.toContainText("nothing was said of the account");
  await page.unrouteAll({ behavior: "ignoreErrors" });
  app.close();
});

test("after an admin's word on the workspace, the account of an owner still waits, and an owner reads what to do", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  const dialog = page.getByRole("alertdialog");
  await here.getByRole("button", { name: "Nobody else uses it" }).click();
  await expect(dialog).not.toContainText("For those, an owner has to say it.");
  await dialog.getByRole("button", { name: "Yes, only Northwind Dental uses it" }).click();
  await expect(here).toContainText("without asking");
  await expect(here).not.toContainText("accounts of owners");
  await here.getByRole("button", { name: "Ask about each again" }).click();
  await expect(here.getByRole("button", { name: "Nobody else uses it" })).toBeVisible();

  // Sam and Jonas are owners too. Sam loses the app, and Jonas leaves. The same page for an admin.
  const becomes = (role: string, name: string) => hallkeep.database`
    UPDATE membership_roles SET role_id = (
      SELECT id FROM roles r WHERE key = ${role} AND r.organization_id IS NOT DISTINCT FROM
        (SELECT organization_id FROM roles WHERE id = role_id))
    WHERE membership_id = (SELECT id FROM memberships WHERE name = ${name})`;
  for (const name of ["Sam Whitlock", "Jonas Weber"]) {
    await ask(page, hallkeep, "POST", `/people/${people.get(name)}/roles`, { role: "owner" });
  }
  const known = async () => (await ask<{ known: number }>(page, hallkeep, "GET", path)).known;
  await expect.poll(known, { timeout: 20_000 }).toBe(3);
  await ask(page, hallkeep, "DELETE", `/groups/${groups.get("front-desk")}/members/${people.get("Sam Whitlock")}`);
  await ask(page, hallkeep, "DELETE", `/people/${people.get("Jonas Weber")}`);
  const waits = async () => (await ask<{ waiting: number }>(page, hallkeep, "GET", path)).waiting;
  await expect.poll(waits, { timeout: 20_000 }).toBe(2);
  await becomes("admin", "Robin Vega");
  await page.reload();
  await here.getByRole("button", { name: "Nobody else uses it" }).click();
  await expect(dialog).toContainText("2 accounts of owners wait, and wait on after this.");
  await expect(dialog).toContainText("The accounts of owners are still asked about. For those, an owner has to say it.");
  await dialog.getByRole("button", { name: "Yes, only Northwind Dental uses it" }).click();
  const still = "It was not an owner who said so, so the accounts of owners are still asked about. 2 wait now.";
  await expect(here).toContainText(still);
  const asOwner = here.getByRole("button", { name: "Say it as an owner" });
  await expect(asOwner).toHaveCount(0);
  const on = () => app.accounts.filter((one) => one.active).map((one) => one.userName.split(".")[0]);
  expect(on().sort()).toEqual(["ana", "jonas", "sam"]);

  // An owner says it on top, and then it holds for the accounts of owners too.
  await becomes("owner", "Robin Vega");
  await page.reload();
  await expect(here).toContainText(still);
  await asOwner.click();
  await expect(dialog).toContainText("Up to 2 accounts that wait until now are turned off.");
  await expect(dialog).toContainText("the account of an owner who loses Patient recall here is turned off");
  await expect(dialog).not.toContainText("The accounts of owners are still asked about.");
  await dialog.getByRole("button", { name: "Yes, only Northwind Dental uses it" }).click();
  await expect(asOwner).toHaveCount(0);
  await expect(here).not.toContainText("accounts of owners");
  await expect.poll(on, { timeout: 20_000 }).toEqual(["ana"]);
  app.close();
});

test("deletions above the limit of a day wait, and take one yes together", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(150_000);
  const { at, path, groups, people } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  // Three in a day go without a word, however few there are.
  const others = ["Tomas Lind", "Mina Okafor"];
  const member = (name: string) => `/groups/${groups.get("front-desk")}/members/${people.get(name)}`;
  for (const name of others) {
    await ask(page, hallkeep, "POST", `/groups/${groups.get("front-desk")}/members`, { person: people.get(name) });
  }
  await lookedAfter(page, hallkeep, path, app, { closing: "delete" });
  const now = () =>
    ask<{ known: number; waiting: number; closed_when_said: number }>(page, hallkeep, "GET", path);
  await expect.poll(async () => (await now()).known, { timeout: 20_000 }).toBe(5);
  await ask(page, hallkeep, "POST", `${path}/workspace`, { own: true, closes: 0 });
  // One after the other: where who has the app goes on changing, an account is only turned off, and a person is asked.
  const leave = [...others, "Ana Duarte", "Jonas Weber", "Sam Whitlock"];
  for (const [at, name] of leave.entries()) {
    await ask(page, hallkeep, "DELETE", member(name));
    const is = async () => [app.accounts.length, (await now()).waiting];
    await expect.poll(is, { timeout: 20_000 }).toEqual([Math.max(4 - at, 2), Math.max(at - 2, 0)]);
  }
  await page.goto(at);
  const here = section(page);
  await expect(question(page)).toHaveText(/^Delete .*'s account in Patient recall for good\?$/);
  await here.getByRole("button", { name: "See what differs now" }).click();
  await expect(here).toContainText("2 accounts would be deleted for good", { timeout: 20_000 });
  expect(app.accounts.length).toBe(2);
  // As if somebody had said of one that it is not theirs, and of two more among thirty that no name is read of. The yes to
  // all says so by its name, and how many there are besides.
  await page.route(`**${path}/preview`, async (route) => {
    const answer = await route.fetch();
    const { last, ...rest } = await answer.json();
    const has = (counts: object, n: number) => ({ ...counts, delete: n });
    const said_not_theirs = has(last.said_not_theirs, 3);
    const many = { ...last, counts: has(last.counts, 32), said_not_theirs };
    await route.fulfill({ response: answer, json: { ...rest, last: many } });
  });
  await page.route("**/lines?**", async (route) => {
    const answer = await route.fetch();
    const { items, ...rest } = await answer.json();
    const [first, ...more] = items;
    await route.fulfill({ response: answer, json: { items: [{ ...first, said_not_theirs: true }, ...more], ...rest } });
  });
  await page.reload();
  await expect(here).toContainText("32 accounts would be deleted for good. Of 3 somebody had said that they are not theirs");
  await here.getByRole("button", { name: "Delete 32 accounts for good" }).click();
  const named = page.getByRole("alertdialog").getByRole("listitem");
  await expect(named.filter({ hasText: "Somebody had said that this account is not theirs" })).toHaveCount(1);
  await expect(named.filter({ hasText: "30 more, who stand in the list behind this" })).toHaveCount(1);
  await expect(named.filter({ hasText: "Of 2 of those that are not named here" })).toHaveCount(1);
  await shot(page.getByRole("alertdialog"), "deletes-not-theirs");
  await page.unroute(`**${path}/preview`);
  await page.getByRole("alertdialog").getByRole("button", { name: "Yes, delete for good" }).click();
  const agreed = /Somebody said yes today at .* to deleting 2 accounts for good\./;
  await expect(here).toContainText(agreed);
  await expect(here.getByRole("button", { name: /^Delete/ })).toHaveCount(0);
  await expect.poll(() => app.accounts.length, { timeout: 30_000 }).toBe(0);
  // Whoever comes later reads the same, and is offered no second yes.
  await page.reload();
  await expect(here).toContainText(agreed);
  await expect(here.getByRole("button", { name: /^Delete/ })).toHaveCount(0);
  app.close();
});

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
  await expect(question(page)).toHaveText("Turn off Ana Duarte's account in Patient recall?");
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
  // Nobody is asked about them.
  await expect(here.getByRole("heading", { name: "What waits for somebody's word" })).toHaveCount(0);
  await expect(question(page)).toHaveCount(0);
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
  // A job of ours can ask the app before this does: then it has stopped by itself, rightly, and this is refused.
  const asked = await page.request.post(`${hallkeep.address}/api/v1/organizations/northwind-dental${path}/preview`, {
    headers: { origin: hallkeep.address },
  });
  if (!asked.ok()) expect(await asked.json()).toMatchObject({ code: "app_provisioning_stopped" });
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

/** The look that Hallkeep takes at an app's list by itself, now in place of at night. */
const looksByItself = (hallkeep: Hallkeep, app: string) => hallkeep.database`
  INSERT INTO jobs (id, organization_id, kind, app_id, key, next_at)
    SELECT gen_random_uuid(), organization_id, 'read_accounts', id,
      concat_ws(' ', 'read_accounts', id, 'by itself'), now() FROM apps WHERE id = ${app}`;

test("what a night found is shown and not done, until somebody has it put right each night", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(150_000);
  const { at, path, id } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(() => app.accounts.length, { timeout: 20_000 }).toBe(3);
  const is = () => ask<{ known: number; being_done: number }>(page, hallkeep, "GET", path);
  await expect.poll(async () => (await is()).known, { timeout: 20_000 }).toBe(3);
  await expect.poll(async () => (await is()).being_done, { timeout: 20_000 }).toBe(0);
  const sams = () => app.accounts.find((one) => one.userName.startsWith("sam"));
  const goesOff = () => {
    const one = sams();
    if (one !== undefined) one.active = false;
  };
  await looksByItself(hallkeep, id);
  await page.goto(at);
  const here = section(page);
  await expect(async () => {
    await page.reload();
    await expect(here).toContainText("each account was as it should be", { timeout: 2_000 });
  }).toPass({ timeout: 30_000 });

  goesOff();
  const writes = app.writes.length;
  await looksByItself(hallkeep, id);
  await expect(async () => {
    await page.reload();
    await expect(here).toContainText(/Hallkeep looked today at .*, and 1 account was not as it should be\./, {
      timeout: 2_000,
    });
  }).toPass({ timeout: 30_000 });
  await expect(here).toContainText("Sam Whitlock");
  await expect(here).toContainText("Nothing was done about it.");
  await expect(here.getByRole("button", { name: /^Yes/ })).toHaveCount(0);
  expect([sams()?.active, app.writes.length]).toEqual([false, writes]);

  // Somebody asks for it, and then there is a yes.
  await here.getByRole("button", { name: "See what differs now" }).click();
  await expect(here.getByRole("button", { name: "Yes: change 1" })).toBeVisible({ timeout: 20_000 });

  // With this set, the next night does it by itself.
  await here.locator("summary", { hasText: "Advanced" }).click();
  await here.getByRole("checkbox", { name: "Put right each night what differs" }).check();
  await expect(here).not.toContainText("the accounts have to be read again");
  await here.getByRole("button", { name: "Save", exact: true }).click();
  await expect(here).toContainText("11 settings, 1 not the usual");
  await looksByItself(hallkeep, id);
  await expect.poll(() => sams()?.active, { timeout: 30_000 }).toBe(true);
  app.close();
});

test("closing by deleting is warned of, and what an app does otherwise is sent as the API has it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await page.goto(at);
  const here = section(page);
  await here.locator("summary", { hasText: "Advanced" }).click();
  await expect(here).toContainText("11 settings, all as usual");
  const sent: unknown[] = [];
  page.on("request", (one) => {
    if (one.method() === "PATCH") sent.push(one.postDataJSON());
  });
  await expect(here).not.toContainText("nothing brings it back");
  await here.getByRole("radio", { name: "Delete it for good" }).check();
  await expect(here).toContainText("Whatever is in it goes with it, and nothing brings it back. Up to 3 are deleted");
  await expect(here).toContainText("each yes that is not done yet is asked for anew");
  await here.getByRole("radio", { name: "The whole account, with PUT" }).check();
  await here.getByRole("checkbox", { name: "It takes only plain JSON" }).check();
  await here.getByRole("button", { name: "Save", exact: true }).click();
  await expect(here).toContainText("11 settings, 3 not the usual");
  expect(sent).toEqual([{ closing: "delete", ways: { changes: "put", plain_json: true } }]);

  // A new token goes from here too, with the address that it is for. Not while something is still being done with the old
  // one: the app would refuse that, everything would stop, and the form would move to the top.
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).being_done, { timeout: 30_000 }).toBe(0);
  await token(page).fill("another-token");
  app.token = "another-token";
  await here.getByRole("button", { name: TRY }).click();
  await expect.poll(() => sent.length).toBe(2);
  expect(sent[1]).toEqual({ address: app.address, token: "another-token" });
  await expect(token(page)).toHaveValue("");
  app.close();
});

test("turning the app off and ending it say what stays, and that is said until it is read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { at, path } = await recall(hallkeep, page);
  const app = await AccountsApp.open();
  await lookedAfter(page, hallkeep, path, app);
  await expect.poll(async () => (await nowOf(page, hallkeep, path)).known, { timeout: 20_000 }).toBe(3);
  await expect.poll(() => app.accounts.length, { timeout: 20_000 }).toBe(3);
  await page.goto(at);
  const here = section(page);
  const dialog = page.getByRole("alertdialog");
  // Both parts called Advanced: that of the accounts, and that of the app.
  const advanced = beside(page).locator("summary", { hasText: "Advanced" });
  await expect(advanced).toHaveCount(2);
  for (const one of await advanced.all()) await one.click();
  await beside(page).getByRole("button", { name: "Turn Patient recall off" }).click();
  await expect(dialog).toContainText("The accounts that people have in Patient recall stay as they are there.");
  await dialog.getByRole("button", { name: "Keep Patient recall on" }).click();

  const stop = here.getByRole("button", { name: "Stop looking after the accounts" });
  await stop.click();
  await expect(dialog).toContainText("The accounts of 3 people stay in Patient recall as they are.");
  await expect(dialog).toContainText("take Patient recall from their people");
  await dialog.getByRole("button", { name: "Go on looking after them" }).click();
  expect((await nowOf(page, hallkeep, path)).state).toBe("on");

  // It is done, and the answer is lost.
  const writes = app.writes.length;
  await page.route(`**${path}`, async (route) => {
    if (route.request().method() !== "DELETE") return route.fallback();
    await route.fetch();
    await route.abort("connectionreset");
  });
  await stop.click();
  await dialog.getByRole("button", { name: "Yes, stop" }).click();
  await expect(dialog).toHaveCount(0, { timeout: 20_000 });
  const gone = "Hallkeep looks after the accounts in Patient recall no more. Each stays there as it was.";
  await expect(here).toContainText(gone);
  await expect(here.getByRole("button", { name: SET_UP })).toBeVisible();
  expect(app.writes.length).toBe(writes);
  expect(app.accounts.filter((one) => one.active)).toHaveLength(3);
  await page.reload();
  await expect(here).toContainText(gone);
  await here.getByRole("button", { name: "I have read this" }).click();
  await expect(here).not.toContainText(gone);
  app.close();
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
  const { last } = await ask<{ last: { id: string } }>(page, hallkeep, "GET", `${path}/preview`);
  await ask(page, hallkeep, "POST", `${path}/preview/${last.id}/yes`, { part: "usual" });
  // Once somebody has looked at it there is a yes to it.
  await look("accounts-question", at, async () => {
    await expect(question(page)).toHaveText(/Is it Jonas Weber's/, { timeout: 20_000 });
    await question(page).scrollIntoViewIfNeeded();
  });
  if (process.env.SHOTS !== undefined) {
    const { width } = page.viewportSize() ?? { width: 0 };
    await here.screenshot({ path: `shots/console-accounts-asked-${width}-${test.info().title.split(" ").at(-1)}.png` });
  }
  await look("accounts-workspace", at, () => here.getByRole("button", { name: "Nobody else uses it" }).click());
  await looksByItself(hallkeep, id);
  await look("accounts-night", at, async () => {
    await expect(async () => {
      await page.reload();
      await expect(here).toContainText("nothing differed but what waits for somebody's word", { timeout: 2_000 });
    }).toPass({ timeout: 30_000 });
    await here.locator("summary", { hasText: "Advanced" }).click();
    await here.getByRole("radio", { name: "Delete it for good" }).check();
    await here.getByRole("heading", { name: "What Hallkeep found by itself" }).scrollIntoViewIfNeeded();
  });
  if (process.env.SHOTS !== undefined) {
    const { width } = page.viewportSize() ?? { width: 0 };
    await here.screenshot({ path: `shots/console-accounts-more-${width}-${test.info().title.split(" ").at(-1)}.png` });
  }
  // It is open, since what was chosen there is not saved.
  await look("accounts-stop", at, async () => {
    await here.getByRole("button", { name: "Stop looking after the accounts" }).click();
  });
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

for (const closing of ["delete", "deactivate"]) {
  test(`two clicks on one line under "Who can use it" ${closing} the account of one person`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    test.setTimeout(120_000);
    const { id, at, path, people } = await recall(hallkeep, page);
    for (const name of ["Tomas Lind", "Mina Okafor"]) {
      await ask(page, hallkeep, "POST", "/access", { app: id, person: people.get(name) });
    }
    const app = await AccountsApp.open();
    app.token = "the-token";
    await ask(page, hallkeep, "PATCH", path, { address: app.address, token: app.token, closing });
    type Preview = { last: { id: string } | null };
    await ask(page, hallkeep, "POST", `${path}/preview`);
    const last = async () => (await ask<Preview>(page, hallkeep, "GET", `${path}/preview`)).last;
    await expect.poll(last, { timeout: 30_000 }).not.toBeNull();
    await ask(page, hallkeep, "POST", `${path}/preview/${(await last())?.id}/yes`, { part: "usual" });
    const is = () =>
      ask<{ known: number; being_done: number; closed_when_said: number }>(page, hallkeep, "GET", path);
    await expect.poll(is, { timeout: 30_000 }).toMatchObject({ known: 5, being_done: 0 });
    await ask(page, hallkeep, "POST", `${path}/workspace`, { own: true, closes: (await is()).closed_when_said });

    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto(at);
    const who = beside(page).getByRole("list", { name: "Who can use it", exact: true }).getByRole("listitem");
    const take = who.filter({ hasText: "Mina Okafor" }).getByRole("button", { name: /Take access away/ });
    await expect(take).toBeEnabled();
    await take.scrollIntoViewIfNeeded();
    // The button of Tomas, who moved up, is the one that the second press falls on.
    await pressedTwice(page, take, 20, 15);

    const open = () => app.accounts.filter((one) => one.active).map((one) => one.userName);
    await expect.poll(open, { timeout: 30_000 }).not.toContain("mina.okafor@example.com");
    await expect(who.filter({ hasText: "Tomas Lind" })).toHaveCount(1);
    await expect.poll(async () => (await is()).being_done, { timeout: 30_000 }).toBe(0);
    expect(open()).toContain("tomas.lind@example.com");
    app.close();
  });
}
