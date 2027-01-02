import type { Page } from "@playwright/test";
import { ask, beside, held, listTitle, northwind, pictures, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

/** With SHOTS=1, what is on the screen now at both widths, light and dark, held to the rules. */
async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1440, height: 900 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const height = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(height, width === 360 ? 780 : 900) });
      await held(page, name, `${width}-${colorScheme}`);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

test("who did that, and when: looked through, opened beside, and taken along", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home, groups } = await northwind(hallkeep, page);
  const rules = await page.request.get(
    `${hallkeep.address}/api/v1/organizations/northwind-dental/rules`,
  );
  await page.request.patch(`${hallkeep.address}/api/v1/organizations/northwind-dental/rules`, {
    headers: { origin: hallkeep.address, "if-match": rules.headers()["etag"] ?? "" },
    data: { longest_hours: 24 },
  });

  await page.goto(`${home}/audit-log`);
  await expect(title(page)).toHaveText(/^\d+ things happened today$/);
  await shown(page, "walk-audit");

  // A word for what happened is one way to look.
  await page.getByLabel("Find in the log").fill("rules");
  await page.getByRole("button", { name: "sign-in rules", exact: true }).click();
  await expect(page).toHaveURL(/what=sign_in_rules_changed/);
  await expect(title(page)).toHaveText("1 change of the sign-in rules");
  const opens = page.getByRole("button", { name: /open the entry$/ });
  await expect(opens).toHaveCount(1);
  await opens.click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(
    "The sign-in rules were changed",
  );
  await expect(beside(page)).toContainText("how long a sign-in counts");
  await expect(beside(page)).toContainText("7 days");
  await expect(beside(page)).toContainText("24 hours");
  await shown(page, "walk-entry");

  // A name is another, and what is looked for stands in the address.
  await page.getByLabel("Find in the log").fill("front");
  await page.getByRole("button", { name: "about Front desk" }).click();
  await expect(page).toHaveURL(new RegExp(`about=group.${groups.get("front-desk")}`));
  await expect(listTitle(page)).toHaveText("No changes of the sign-in rules about Front desk");
  await page.getByRole("button", { name: "Remove the filter sign-in rules" }).click();
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page.getByLabel("From").fill("2020-12-01");
  await page.reload();
  await expect(listTitle(page)).toHaveText(
    /^\d+ things about Front desk since 1 December 2020$/,
  );
  await expect(page.getByRole("list", { name: "Looked for" })).toContainText("about Front desk");
  await expect(page.locator(".entries")).toContainText(/Ana Duarte.* in .*Front desk/);
  await shown(page, "walk-filtered");

  // On a phone the arrow at the right of a line opens it too.
  await page.setViewportSize({ width: 360, height: 780 });
  const back = page.getByRole("button", { name: "Back to Audit log" });
  await back.click();
  await page.locator(".entry-arrow").first().click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toBeVisible();
  await back.click();
  await page.setViewportSize({ width: 1440, height: 900 });

  const link = page.getByRole("link", { name: "Download as a file" });
  await expect(link).toHaveAttribute("href", /export\?about=/);
  const file = await page.request.get(
    `${hallkeep.address}${await link.getAttribute("href")}`,
  );
  const lines = (await file.text()).trim().split("\n");
  expect(lines.length).toBeGreaterThan(2);
  expect(lines.every((line) => line.includes("front-desk") || line.includes("Front desk"))).toBe(
    true,
  );
});

/** What somebody else wrote, as long and as hostile as it gets. */
const HOSTILE = `<img src=x onerror=alert(1)></p>\u202e\u2066${"W".repeat(5000)}\u200f &amp; {app}`;

test("text that others wrote leaves every page whole", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(120_000);
  const { groups, apps, home } = await northwind(hallkeep, page);
  const alerts: string[] = [];
  page.on("dialog", (dialog) => {
    alerts.push(dialog.message());
    dialog.dismiss();
  });
  const db = hallkeep.database;
  const group = groups.get("front-desk") as string;
  const app = apps.get("wiki") as string;
  // A title holds 200 characters at most; the log holds what it is given.
  const title200 = HOSTILE.slice(0, 200);
  await db`UPDATE groups SET title = ${title200} WHERE id = ${group}`;
  await db`UPDATE apps SET title = ${title200} WHERE id = ${app}`;
  await db`UPDATE organizations SET title = ${title200}`;
  const details = {
    app: { id: app, name: "wiki", title: HOSTILE },
    group: { id: group, name: "front-desk", title: HOSTILE },
    address: HOSTILE,
    changes: [{ field: HOSTILE, from: HOSTILE, to: HOSTILE }],
  };
  await db`INSERT INTO audit_log
      (id, organization_id, at, kind, actor, actor_id, actor_name, details)
    SELECT gen_random_uuid(), id, now(), 'app_changed', 'agent', gen_random_uuid(),
      ${HOSTILE}, ${db.json(details)} FROM organizations`;

  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(`${home}/audit-log?about=group.${group}`);
    await expect(page.locator(".entries")).toContainText("WWWW");
    // The title holds the beginning of the name, and the words under it all of it.
    await expect(title(page).first()).toContainText("…");
    expect((await title(page).first().innerText()).length).toBeLessThan(80);
    await expect(page.getByRole("list", { name: "Looked for" })).toContainText(title200.slice(-40));
    await held(page, "hostile-log", `${width}`);
    await page.locator(".entry-when").first().click();
    await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("An app was changed");
    await held(page, "hostile-entry", `${width}`);
    await page.goto(`${home}/settings?open=setting.name`);
    await expect(beside(page)).toContainText("WWWW");
    await held(page, "hostile-settings", `${width}`);
  }
  expect(alerts).toEqual([]);
  expect(await page.locator("img[src=x]").count()).toBe(0);
});

pictures(async ({ look, groups }) => {
  await look("audit", "/audit-log");
  await look("audit-filtered", `/audit-log?about=group.${groups.get("front-desk")}`);
});

test("a word of a line finds the lines of its kind", async ({ hallkeep, device: _, page }) => {
  const { home, people } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "POST", `/people/${people.get("Ana Duarte")}/roles`, { role: "admin" });
  await page.goto(`${home}/audit-log`);
  const find = page.getByLabel("Find in the log");
  const offers = page.getByRole("list", { name: "What can be looked for" });
  // "gave Ana Duarte the role admin": no kind is called so.
  await find.fill("admin");
  await offers.getByRole("button", { name: "roles given" }).click();
  await expect(page.locator(".entries")).toContainText("the role admin");
  // Of a kind that is only told, too.
  await page.getByRole("button", { name: "Remove the filter roles given" }).click();
  await find.fill("approved");
  await offers.getByRole("button", { name: "A yes or no was given" }).click();
  await expect(page).toHaveURL(/what=approval_answered/);
});

test("typing alone looks for nothing, so the log is put away until something is pressed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/audit-log`);
  const entries = page.locator(".entries");
  await expect(entries).toBeVisible();
  await page.getByLabel("Find in the log").fill("Ana");
  await expect(page.getByText("Press what you mean, and the log shows only that.")).toBeVisible();
  await expect(entries).toHaveCount(0);
  await held(page, "audit-offered", "1440");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark" });
  await held(page, "audit-offered", "360-dark");
  await page.getByLabel("Find in the log").fill("");
  await expect(entries).toBeVisible();
});

test("two words name who and what, and what names nothing shows nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/audit-log`);
  const find = page.getByLabel("Find in the log");
  const entries = page.locator(".entries");
  await expect(entries).toBeVisible();
  await find.fill("qqq zzz");
  await expect(page.getByText("The lines themselves are not searched.")).toBeVisible();
  await expect(entries).toHaveCount(0);
  await find.fill("Ana Grafana");
  // What names both stands first, and what one did to the other after it.
  const offers = page.getByRole("list", { name: "What can be looked for" }).getByRole("button");
  await expect(offers.first()).toHaveText(/^about Ana Duarte.* and Grafana$/);
  await expect(offers.nth(1)).toHaveText(/^by Ana Duarte.*, about Grafana$/);
  await offers.first().click();
  const ana = `about=person\\.${people.get("Ana Duarte")}`;
  await expect(page).toHaveURL(new RegExp(`${ana}&about=app\\.${apps.get("grafana")}`));
  await expect(find).toHaveValue("");
  const chosen = page.getByRole("list", { name: "Looked for" });
  await expect(chosen.getByRole("listitem")).toHaveCount(2);
  await expect(title(page).first()).toContainText("about Ana Duarte and Grafana");
  // One app takes the place of another, and the person stays.
  await find.fill("Wiki");
  await page.getByRole("button", { name: "about Wiki" }).click();
  await expect(page).toHaveURL(new RegExp(`${ana}&about=app\\.${apps.get("wiki")}`));
  await chosen.getByRole("button", { name: /Ana Duarte/ }).click();
  await expect(chosen.getByRole("listitem")).toHaveText([/about Wiki/]);
  const file = page.getByRole("link", { name: "Download as a file" });
  await expect(file).toHaveAttribute("href", new RegExp(`about=${apps.get("wiki")}$`));

  // With one thing on offer, "Filter" takes it, and so does Enter in the field.
  for (const press of [
    () => page.getByRole("button", { name: "Filter", exact: true }).click(),
    () => find.press("Enter"),
  ]) {
    await page.goto(`${home}/audit-log`);
    await find.fill("Bookkeeping");
    await expect(page.getByRole("button", { name: "about Bookkeeping" })).toBeVisible();
    await press();
    await expect(page).toHaveURL(/about=group\./);
    await expect(find).toHaveValue("");
  }
});

test("on a phone nothing of the log or of a form moves once a finger can press it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps, people } = await northwind(hallkeep, page);
  await page.setViewportSize({ width: 360, height: 780 });
  // Each page, with what it waits for last and what a finger would reach for.
  const pages = [
    {
      // Its title grows to two lines, over the field.
      path: `/audit-log?about=person.${people.get("Ana Duarte")}&about=app.${apps.get("wiki")}`,
      held: /\/api\/v1\/.*\/(audit-log\?|people\/)/,
      pressed: page.getByLabel("Find in the log"),
    },
    {
      // The groups stand above the button.
      path: "/people?open=new-person",
      held: /\/api\/v1\/.*\/groups\?/,
      pressed: page.getByRole("button", { name: /^Send/ }),
    },
    {
      // The list stands above the box under it.
      path: "/people",
      held: /\/api\/v1\/.*\/people\?/,
      pressed: page.getByRole("checkbox", { name: "Also show who has left" }),
    },
  ];
  for (const { path, held, pressed } of pages) {
    let comes = () => {};
    const late = new Promise<void>((done) => {
      comes = done;
    });
    await page.route(held, async (route) => {
      await late;
      await route.continue();
    });
    await page.goto(home + path);
    // There for who reads it aloud or reaches it by keyboard, and not yet for a finger.
    await expect(pressed).toHaveCSS("pointer-events", "none");
    comes();
    await expect(pressed).toHaveCSS("pointer-events", "auto");
    const at = await pressed.boundingBox();
    await page.waitForLoadState("networkidle");
    // Not to the last digit: a page that slides in can be a fraction of a pixel from its place.
    const now = await pressed.boundingBox();
    for (const side of ["x", "y", "width", "height"] as const) {
      const moved = Math.abs((now?.[side] ?? Number.NaN) - (at?.[side] ?? Number.NaN));
      expect(moved, `${path}, ${side}`).toBeLessThan(1);
    }
    await page.unrouteAll({ behavior: "wait" });
  }
});

test("an agent is called an agent, so that one called owner is not read as a person", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const db = hallkeep.database;
  const details = { app: { id: apps.get("wiki"), name: "wiki", title: "Wiki" } };
  await db`INSERT INTO audit_log
      (id, organization_id, at, kind, actor, actor_id, actor_name, details)
    SELECT gen_random_uuid(), id, now(), 'app_added', 'agent', gen_random_uuid(),
      'owner', ${db.json(details)} FROM organizations`;
  await page.goto(`${home}/audit-log`);
  // Read aloud, the mark's own word "Agent" says it.
  await expect(page.locator(".entries li").first()).toContainText(
    "The agent Agent owner added the app App Wiki",
  );
});
