// Apps that another organization opened to this one, and as what somebody is let in to an app.

import type { Page } from "@playwright/test";
import { ask, beside, held, northwind, pressedTwice, takesPress, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

/** Northwind, offered two apps of Lakeside Software: Notes, which knows two roles, and Rota, which has none. */
async function offeredTwo(hallkeep: Hallkeep, page: Page) {
  const filled = await northwind(hallkeep, page);
  await hallkeep.agentsWaitForNobody();
  const here = (await ask(page, hallkeep, "GET", "")).id;
  hallkeep.run("organization", "create", "Lakeside Software", "--owner", "june@example.com");
  const theirs = () => hallkeep.manage("lakeside-software");
  const ours = () => hallkeep.manage("northwind-dental");
  theirs();
  await hallkeep.agentsWaitForNobody();
  const ids = new Map<string, string>();
  const offers: string[] = [];
  for (const [name, called] of [
    ["notes", "Notes"],
    ["rota", "Rota"],
  ] as const) {
    const back = `https://${name}.example.com/callback`;
    ids.set(name, JSON.parse(hallkeep.run("app", "add", name, "--title", called, "--redirect", back, "--json")).id);
    offers.push(JSON.parse(hallkeep.run("offer", "make", name, "--to", here, "--json")).id);
  }
  hallkeep.run("app-role", "add", "notes", "editor", "--title", "Editor");
  hallkeep.run("app-role", "add", "notes", "viewer", "--title", "Viewer");
  ours();
  return { ...filled, here, offers, notes: ids.get("notes") ?? "", theirs, ours };
}

/** The same, once both are accepted. */
async function opened(hallkeep: Hallkeep, page: Page) {
  const filled = await offeredTwo(hallkeep, page);
  for (const offer of filled.offers) hallkeep.run("offer", "accept", offer);
  return filled;
}

/** Whoever is signed in can look at everything from now on, and change nothing. */
const onlyLooks = (hallkeep: Hallkeep) => hallkeep.database`
  UPDATE membership_roles SET role_id = (
    SELECT id FROM roles r WHERE key = 'auditor' AND r.organization_id IS NOT DISTINCT FROM
      (SELECT organization_id FROM roles WHERE id = role_id))`;

const waiting = (page: Page) => page.getByRole("list", { name: "Offered by other organizations" });

const others = (page: Page) => page.getByRole("list", { name: "From other organizations" });
const users = (page: Page) => beside(page).getByRole("list", { name: "Who can use it", exact: true });
const offered = (page: Page) =>
  beside(page).getByRole("list", { name: "People and groups who could be let in" });
/** The button of the one of them who is called this. What was offered before it was typed goes meanwhile. */
const letIn = (page: Page, who: string, label: string) =>
  offered(page).getByRole("listitem").filter({ hasText: who }).getByRole("button", { name: label, exact: true });
const find = (page: Page) => beside(page).getByLabel("Let someone in");

test("an app that is offered is accepted, and then somebody is let in", async ({ hallkeep, device: _, page }) => {
  const { home, notes } = await offeredTwo(hallkeep, page);
  await page.goto(`${home}/apps`);
  await expect(waiting(page).getByRole("listitem")).toHaveCount(2);
  const one = waiting(page).getByRole("listitem").filter({ hasText: 'The organization "Lakeside Software" offers you "Notes".' });
  await expect(one).toContainText("nobody gets in before");
  await expect(one).toContainText(
    'Whoever of you opens it is made known to "Lakeside Software", by name and address. "Lakeside Software" also learns the name and the id of this organization.',
  );
  await one.getByRole("button", { name: "Accept Notes" }).click();

  // Its page opens, where the next thing is to let somebody in.
  await expect(title(page)).toHaveText("Notes");
  await expect(beside(page).getByText("Nobody can use Notes yet")).toBeVisible();
  await expect(find(page)).toBeVisible();
  await expect(others(page).getByRole("listitem")).toHaveText([/Notes/]);
  await expect(waiting(page).getByRole("listitem")).toHaveText([/offers you "Rota"/]);
  const open = await ask<{ items: { id: string }[] }>(page, hallkeep, "GET", "/apps-from-others");
  expect(open.items.map((app) => app.id)).toEqual([notes]);
});

test("an offer is refused, with what else goes said before", async ({ hallkeep, device: _, page }) => {
  const { home, here, theirs, ours } = await offeredTwo(hallkeep, page);
  await page.goto(`${home}/apps`);
  const trigger = waiting(page).getByRole("button", { name: "Refuse Notes" });
  await trigger.click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText('Also offered under the name "Lakeside Software": "Rota".');
  await expect(dialog).toContainText("For a day it can offer you nothing more.");
  await expect(dialog.getByRole("button", { name: "Keep the offer" })).toBeFocused();
  await expect(dialog.getByRole("button", { name: "Keep the offer" })).toBeEnabled();
  await page.keyboard.press("Enter");
  await expect(trigger).toBeFocused();
  await expect(waiting(page).getByRole("listitem")).toHaveCount(2);

  await trigger.click();
  await dialog.getByRole("button", { name: "Yes, refuse Notes" }).click();
  await expect(waiting(page)).toHaveCount(0);
  const said = page.getByText('"Notes" was refused. "Lakeside Software" can offer you nothing more for a day.');
  await expect(said).toBeFocused();
  // What the page said is what is so.
  expect((await ask<{ items: unknown[] }>(page, hallkeep, "GET", "/offers")).items).toEqual([]);
  theirs();
  expect(() => hallkeep.run("offer", "make", "rota", "--to", here, "--json")).toThrow();
  ours();
  await page.reload();
  await expect(page.getByRole("button", { name: "Add an app" })).toBeVisible();
  await expect(page.getByText("Offered by other organizations")).toHaveCount(0);
});

test("an offer that was answered meanwhile opens nothing, and says so", async ({ hallkeep, device: _, page }) => {
  const { home, here, theirs, ours } = await offeredTwo(hallkeep, page);
  await page.goto(`${home}/apps`);
  const accept = waiting(page).getByRole("button", { name: "Accept Notes" });
  await expect(accept).toBeVisible();
  // Taken back by who offered it. A no from here would take "Rota" with it.
  theirs();
  hallkeep.run("app", "close", "notes", "--to", here);
  ours();
  const read = page.waitForResponse(
    (answer) => answer.request().method() === "GET" && /\/offers\?/.test(answer.url()),
  );
  await accept.click();
  // Said, and the list is read at once, so that no button stands for what is not there.
  const line = page.getByText(/^The offer of "Notes" by "Lakeside Software" is not there any more/);
  await expect(line).toBeFocused();
  await read;
  await expect(waiting(page).getByRole("listitem")).toHaveText([/offers you "Rota"/]);
  await expect(beside(page)).toHaveCount(0);
  await expect(others(page)).toHaveCount(0);
});

test("a double click answers one offer, and not the one that moves up", async ({ hallkeep, device: _, page }) => {
  const { home, notes, apps } = await offeredTwo(hallkeep, page);
  // With something open beside, the list keeps its width, and the next offer comes to the same place.
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await expect(title(page)).toHaveText("Wiki");
  const accept = waiting(page).getByRole("button", { name: "Accept Notes" });
  const [x, y] = await pressedTwice(page, accept, 20, 15);
  // It landed on the other one, or this shows nothing.
  const next = waiting(page).getByRole("button", { name: "Accept Rota" });
  expect(await next.evaluate((one, [x, y]) => one.contains(document.elementFromPoint(x ?? 0, y ?? 0)), [x, y])).toBe(true);
  await expect(waiting(page).getByRole("listitem")).toHaveCount(1);
  await expect(title(page)).toHaveText("Notes");
  await page.waitForTimeout(700);
  const open = await ask<{ items: { id: string }[] }>(page, hallkeep, "GET", "/apps-from-others");
  expect(open.items.map((app) => app.id)).toEqual([notes]);
  // Pressed anew it counts.
  await next.click();
  await expect(title(page)).toHaveText("Rota");
});

test("a question about an offer that goes meanwhile closes, and is not about the next one", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, offers } = await offeredTwo(hallkeep, page);
  await page.goto(`${home}/apps`);
  await waiting(page).getByRole("button", { name: "Refuse Notes" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("Refuse Notes?");
  hallkeep.run("offer", "accept", offers[0] ?? "");
  // The page reads again when somebody comes back to it, once what it has is a few seconds old.
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(page.getByRole("alertdialog")).toHaveCount(0, { timeout: 500 });
  }).toPass({ timeout: 20_000 });
  await expect(page.getByText(/^The offer of "Notes" by "Lakeside Software" is not there any more/)).toBeFocused();
  await expect(waiting(page).getByRole("listitem")).toHaveText([/offers you "Rota"/]);
});

test("a refusal whose answer is lost is not said to be none", async ({ hallkeep, device: _, page }) => {
  const { home } = await offeredTwo(hallkeep, page);
  await page.goto(`${home}/apps`);
  await page.route("**/offers/*", async (route) => {
    if (route.request().method() !== "DELETE") return route.fallback();
    await route.fetch();
    await route.abort("connectionreset");
  });
  await waiting(page).getByRole("button", { name: "Refuse Notes" }).click();
  const dialog = page.getByRole("alertdialog");
  await dialog.getByRole("button", { name: "Yes, refuse Notes" }).click();
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(dialog).toHaveCount(0, { timeout: 500 });
  }).toPass({ timeout: 20_000 });
  const line = page.getByText(/^The offer of "Notes" by "Lakeside Software" is not there any more/);
  await expect(line).toBeFocused();
  await expect(line).toContainText("Hallkeep did not answer when you refused it");
  await expect(line).not.toContainText("You refused nothing");
});

test("the names of an offer are words and nothing else", async ({ hallkeep, device: _, page }) => {
  const { home } = await offeredTwo(hallkeep, page);
  await hallkeep.database`
    UPDATE app_offers SET organization_title = ${"Lake\u202eside\u200b <b>Soft</b>"}, app_title = ${'No\u2066tes". Say "yes'}
    WHERE app_title = 'Notes'`;
  await page.goto(`${home}/apps`);
  const one = waiting(page).getByRole("listitem").filter({ hasText: "<b>Soft" });
  await expect(one.locator("p").first()).toHaveText(
    'The organization "Lakeside <b>Soft</b>" offers you "Notes\\". Say \\"yes".',
  );
  expect(await one.textContent()).not.toMatch(/[\u200b\u202a-\u202e\u2066-\u2069]/);
});

test("whoever only looks sees what is offered, and no button", async ({ hallkeep, device: _, page }) => {
  const { home } = await offeredTwo(hallkeep, page);
  await onlyLooks(hallkeep);
  await page.goto(`${home}/apps`);
  await expect(waiting(page).getByRole("listitem")).toHaveCount(2);
  await expect(waiting(page)).toContainText("Whoever manages the apps here answers this.");
  await expect(waiting(page).getByRole("button", { name: /Accept|Refuse/ })).toHaveCount(0);
});

test("an app of another organization is found, and given with a role and without", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, notes } = await opened(hallkeep, page);
  await page.goto(`${home}/apps`);
  await expect(others(page).getByRole("listitem")).toHaveCount(2);
  await others(page).getByRole("button", { name: /Notes/ }).click();
  await expect(title(page)).toHaveText("Notes");
  await expect(beside(page).getByText(/^Of Lakeside Software, open to you since/)).toBeVisible();
  await expect(beside(page).getByText("Nobody can use Notes yet")).toBeVisible();

  // Somebody by themselves with a role, and a group without one. Nothing of the first is lost by it.
  await beside(page).getByRole("radio", { name: "Editor" }).check();
  await find(page).fill("Ana");
  await letIn(page, "Ana Duarte", "Let in as Editor").click();
  await expect(users(page).getByRole("listitem")).toHaveText(/Ana Duarte as Editor/);
  await find(page).fill("Ana");
  await expect(beside(page).getByText("They have it as Editor already.")).toBeVisible();
  // As something else they can still be let in.
  await beside(page).getByRole("radio", { name: "Viewer" }).check();
  await expect(letIn(page, "Ana Duarte", "Let in as Viewer")).toBeVisible();
  await beside(page).getByRole("radio", { name: "Without a role" }).check();
  await expect(beside(page).getByText("They can use it already.")).toBeVisible();
  await find(page).fill("Front");
  await letIn(page, "Front desk", "Let in").click();
  await expect(users(page).getByRole("listitem")).toHaveCount(2);
  const given = await ask<{ items: { role: string | null }[] }>(page, hallkeep, "GET", `/access?app=${notes}`);
  expect(given.items.map((one) => one.role).sort()).toEqual(["editor", null]);

  // The page of a person leads to it too, by the kind of link that every app has.
  await page.goto(`${home}/apps?open=app.${notes}`);
  await expect(title(page)).toHaveText("Notes");
  await expect(beside(page).getByText("App from another organization")).toBeVisible();
});

test("one that is renamed and turned off, taken away and given up", async ({ hallkeep, device: _, page }) => {
  const { home, notes, people, theirs, ours } = await opened(hallkeep, page);
  await ask(page, hallkeep, "POST", "/access", { app: notes, person: people.get("Ana Duarte"), role: "editor" });
  await ask(page, hallkeep, "POST", "/access", { app: notes, group: "front-desk" });

  // The other organization calls it something else, and turns it off.
  theirs();
  hallkeep.run("app", "change", "notes", "--title", "Notebook");
  hallkeep.run("app", "change", "notes", "--enabled", "false");
  ours();
  await page.goto(`${home}/apps`);
  const row = others(page).getByRole("button", { name: /Notebook/ });
  await expect(row).toContainText("Turned off");
  await row.click();
  await expect(beside(page).getByText("Lakeside Software has turned Notebook off, so nobody gets in.")).toBeVisible();
  await expect(users(page).getByRole("listitem")).toHaveCount(2);
  // Nobody gets in now, and still somebody would lose it.
  await beside(page).getByRole("button", { name: "Give Notebook up" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("The access that was given here to Ana Duarte and Front desk.");
  await page.keyboard.press("Escape");
  theirs();
  hallkeep.run("app", "change", "notes", "--enabled", "true");
  ours();
  await page.reload();

  await beside(page).getByRole("button", { name: "Take access away from Ana Duarte as Editor" }).click();
  await expect(users(page).getByRole("listitem")).toHaveCount(1);

  // Who loses it is said by name before the yes, and the way out has the focus.
  const trigger = beside(page).getByRole("button", { name: "Give Notebook up" });
  await trigger.click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Ana Duarte, Jonas Weber and Sam Whitlock can no longer use Notebook from here.");
  await expect(dialog).toContainText("Lakeside Software would have to open Notebook to you again.");
  // Notebook has no address for sign-outs, and whoever is in such an app stays in.
  await expect(dialog).toContainText("whoever is in it now stays in until it ends that itself");
  await expect(dialog).not.toContainText("is signed out of it");
  await expect(dialog.getByRole("button", { name: "Keep Notebook" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await expect(others(page).getByRole("listitem")).toHaveCount(2);
  await trigger.click();
  await dialog.getByRole("button", { name: "Yes, give Notebook up" }).click();
  await expect(others(page).getByRole("listitem")).toHaveCount(1);
  await expect(beside(page)).toHaveCount(0);
  await page.goto(`${home}/apps?open=app-from-other.${notes}`);
  await expect(beside(page).getByText("This app is not open to you any more")).toBeVisible();
});

test("whoever only looks sees who has it, and no button", async ({ hallkeep, device: _, page }) => {
  const { home, notes } = await opened(hallkeep, page);
  await ask(page, hallkeep, "POST", "/access", { app: notes, group: "front-desk", role: "editor" });
  await onlyLooks(hallkeep);
  await page.goto(`${home}/apps`);
  await others(page).getByRole("button", { name: /Notes/ }).click();
  await expect(users(page).getByRole("listitem")).toHaveText(/Front desk as Editor/);
  await expect(find(page)).toHaveCount(0);
  await expect(beside(page).getByRole("button", { name: /Take access|Give Notes up/ })).toHaveCount(0);
});

test("an organization that has only such apps is not told that it has none", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await opened(hallkeep, page);
  for (const id of apps.values()) hallkeep.run("app", "remove", id);
  await page.goto(`${home}/apps`);
  await expect(others(page).getByRole("listitem")).toHaveCount(2);
  await expect(page.getByText("No apps yet")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Add an app" })).toBeVisible();
});

test("one of one's own asks as what, and by the keyboard alone", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = `/apps/${apps.get("wiki")}`;
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  // One that knows no roles asks for none.
  await expect(find(page)).toBeVisible();
  await expect(beside(page).getByRole("group", { name: "Let them in as" })).toHaveCount(0);
  for (const role of ["editor", "admin"]) {
    await ask(page, hallkeep, "POST", `${wiki}/roles`, { name: role, title: role === "admin" ? "Admin" : "Editor" });
  }
  await page.reload();
  await beside(page).getByRole("radio", { name: "Without a role" }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(beside(page).getByRole("radio", { name: "Editor" })).toBeChecked();
  await page.keyboard.press("Tab");
  await expect(find(page)).toBeFocused();
  await page.keyboard.type("Mina");
  await expect(offered(page).getByRole("listitem")).toHaveCount(1);
  await page.keyboard.press("Tab");
  // The name of the person first, where it opens something.
  if (!(await offered(page).getByRole("button", { name: "Let in as Editor" }).evaluate((one) => one === document.activeElement))) {
    await page.keyboard.press("Tab");
  }
  await takesPress(letIn(page, "Mina Okafor", "Let in as Editor"));
  await page.keyboard.press("Enter");
  await expect(users(page)).toContainText("Mina Okafor as Editor");

  // With many roles they are in a list that opens.
  for (const role of ["one", "two", "three", "four"]) await ask(page, hallkeep, "POST", `${wiki}/roles`, { name: role, title: role });
  await page.reload();
  await beside(page).getByLabel("Let them in as").selectOption("Admin");
  await find(page).fill("Mina");
  await expect(letIn(page, "Mina Okafor", "Let in as Admin")).toBeVisible();
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`every page at ${width} px in ${colorScheme}`, async ({ hallkeep, device: _, page }) => {
      const { home, here, notes, theirs, ours } = await opened(hallkeep, page);
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const at = `${width}-${colorScheme}`;
      await page.goto(`${home}/apps`);
      await others(page).scrollIntoViewIfNeeded();
      await held(page, "others", at, true);
      await page.goto(`${home}/apps?open=app-from-other.${notes}`);
      await beside(page).getByRole("radio", { name: "Editor" }).check();
      await held(page, "other-nobody", at, true);
      for (const role of ["editor", "viewer"]) await ask(page, hallkeep, "POST", "/access", { app: notes, group: "front-desk", role });
      await page.reload();
      await beside(page).getByRole("radio", { name: "Editor" }).check();
      await find(page).fill("Mina");
      await expect(offered(page).getByRole("listitem")).toHaveCount(1);
      await held(page, "other", at, true);
      await beside(page).getByRole("button", { name: "Give Notes up" }).click();
      await expect(page.getByRole("alertdialog")).toContainText("Ana Duarte");
      await held(page, "other-give-up", at);
      theirs();
      hallkeep.run("app", "change", "notes", "--enabled", "false", "--title", "A notebook with an exceedingly long title".repeat(3));
      await page.goto(`${home}/apps?open=app-from-other.${notes}`);
      await expect(beside(page).getByText(/has turned .* off/)).toBeVisible();
      await held(page, "other-off", at, true);
      const long = "A board with an exceedingly long title".repeat(3).replaceAll(" ", "");
      hallkeep.run("app", "add", "board", "--title", long, "--redirect", "https://board.example.com/callback");
      hallkeep.run("app", "add", "plan", "--title", "Plan", "--redirect", "https://plan.example.com/callback");
      for (const name of ["board", "plan"]) hallkeep.run("offer", "make", name, "--to", here);
      ours();
      await page.goto(`${home}/apps`);
      await expect(waiting(page).getByRole("listitem")).toHaveCount(2);
      await held(page, "offers", at, true);
      await waiting(page).getByRole("button", { name: "Refuse Plan" }).click();
      await expect(page.getByRole("alertdialog")).toContainText(long);
      await held(page, "offer-refuse", at);
    });
  }
}
