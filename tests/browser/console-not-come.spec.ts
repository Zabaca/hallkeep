import { randomUUID } from "node:crypto";
import type { Page } from "@playwright/test";
import { addPeople, ask, beside, held, northwind, title } from "./console.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

/** What a move from another login leaves of each: that it made them, and until when their password counts. */
async function brought(hallkeep: Hallkeep, all: { name: string; days?: number }[]) {
  const people = await addPeople(
    hallkeep,
    all.map(({ name }) => ({ name, address: `${name.toLowerCase().replace(" ", ".")}@example.com` })),
  );
  const db = hallkeep.database;
  for (const { name, days } of all) {
    const id = people.get(name) ?? "";
    await db`INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there, name_there, was_made)
      SELECT organization_id, id, person_id, 'authentik', ${randomUUID()}, ${name}, true FROM memberships WHERE id = ${id}`;
    await db`INSERT INTO person_emails (id, person_id, address, verified_at)
      SELECT gen_random_uuid(), person_id, address, now() FROM memberships WHERE id = ${id}`;
    if (days === undefined) continue;
    await db`INSERT INTO passwords (person_id, hash, unused_until)
      SELECT person_id, 'x', now() + make_interval(days => ${days}) FROM memberships WHERE id = ${id}`;
  }
  return people;
}

/** At both widths, light and dark. */
async function shown(page: Page, name: string) {
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const height = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(height, 780) });
      await held(page, name, `${width}-${colorScheme}`);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 1440, height: 900 });
}

test("an admin sees who has not come and writes to those who need a letter", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  // Nothing is said where no move brought anybody.
  await page.goto(`${home}/people`);
  await expect(title(page)).toHaveText("7 people");
  await expect(page.getByText("brought from another login")).toHaveCount(0);

  const people = await brought(hallkeep, [
    { name: "Bea Lindqvist" },
    { name: "Carl Moreau", days: 20 },
    { name: "Dina Farouk" },
    { name: "Emil Novak" },
    { name: "Vera Holt" },
  ]);
  await ask(page, hallkeep, "POST", `/people/${people.get("Emil Novak")}/roles`, { role: "helper" });
  await page.goto(home);
  await expect(page.getByText("5 people who were brought from another login have not come yet.")).toBeVisible();
  await shown(page, "not-come-home");
  await page.getByRole("link", { name: "See who, and send them a letter" }).click();
  await expect(title(page)).toHaveText("5 people have not come yet");
  const at = beside(page);
  await expect(at).toContainText("4 of them get in by a letter alone.");
  // Whoever needs one is marked, and nobody else.
  const box = (name: string) => at.getByRole("checkbox", { name });
  await expect(box("Bea Lindqvist")).toBeChecked();
  await expect(box("Emil Novak")).toHaveCount(0);
  await at.getByText("Whose password still works (1)").click();
  await expect(box("Carl Moreau")).not.toBeChecked();
  await expect(at).toContainText(/\d+ letters can still go today/);
  await expect(at.getByRole("button", { name: "Send 3 letters" })).toBeVisible();
  await shown(page, "not-come");

  // With the keyboard alone, one is taken out and another put in.
  await box("Dina Farouk").focus();
  await page.keyboard.press("Space");
  await box("Carl Moreau").focus();
  await page.keyboard.press("Space");
  await expect(box("Dina Farouk")).not.toBeChecked();
  await expect(box("Carl Moreau")).toBeChecked();
  // Vera leaves between the marking and the press.
  await ask(page, hallkeep, "DELETE", `/people/${people.get("Vera Holt")}`);
  await at.getByRole("button", { name: "Send 3 letters" }).focus();
  await page.keyboard.press("Enter");
  const came = at.getByRole("heading", { name: "2 letters go out now" });
  await expect(came).toBeFocused();
  await expect(at).toContainText("1 person got none");
  await expect(at).toContainText("They have left. To have them back, invite them.");
  await expect(at.getByRole("region", { name: "Were written to" })).toContainText("Bea Lindqvist");
  await shown(page, "not-come-sent");
  await at.getByRole("button", { name: "Write to others" }).click();
  await expect(box("Dina Farouk")).toBeChecked();

  // Bea follows the link, chooses how to sign in, and is off the list.
  const link = await hallkeep.mailbox.link("bea.lindqvist@example.com");
  const context = await browser.newContext();
  const bea = await context.newPage();
  await Device.in(context, bea);
  await bea.goto(link);
  await expect(bea.getByRole("heading", { level: 1 })).toHaveText("Make a passkey, Bea Lindqvist");
  // There was nothing before, so nothing is asked about it.
  await expect(bea.getByRole("radio")).toHaveCount(0);
  await shown(bea, "not-come-letter");
  await bea.getByRole("button", { name: "Make your passkey" }).click();
  await expect(bea).toHaveURL(/\/apps$/);
  await context.close();
  await page.reload();
  await expect(title(page)).toHaveText("3 people have not come yet");
  await expect(at).not.toContainText("Bea Lindqvist");

  await expect(box("Dina Farouk")).toBeChecked();
  await expect(at.getByRole("button", { name: "Send 1 letter" })).toBeVisible();
  for (const name of ["Carl Moreau", "Dina Farouk", "Emil Novak"])
    await ask(page, hallkeep, "DELETE", `/people/${people.get(name)}`);
  await page.reload();
  await expect(title(page)).toHaveText("Everybody has come");
});

test("before the press it says how many letters can go today, and an owner sees whose password stays", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  await brought(hallkeep, [{ name: "Bea Lindqvist" }, { name: "Dina Farouk" }, { name: "Vera Holt" }]);
  let change: Record<string, unknown> = {};
  await page.route("**/not-come/counts", async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), ...change } });
  });
  const at = beside(page);
  const button = at.getByRole("button", { name: /^Send/ });
  const opens = async (changed: Record<string, unknown>) => {
    change = changed;
    await page.goto(`${home}/people?open=not-come`);
    await expect(title(page)).toHaveText("3 people have not come yet");
  };

  await opens({
    letters: { left: 2, most: 200, at_once: 100 },
    owners_who_wait: [{ name: "Vera Holt", address: "vera.holt@example.com" }],
  });
  await expect(at).toContainText(
    "3 are marked, so the first 2 of them get theirs, and nobody can be invited by a letter today.",
  );
  await expect(button).toHaveText("Send 2 letters");
  await expect(at.getByRole("region", { name: "Owners who have not come" })).toContainText("Vera Holt");
  await shown(page, "not-come-few");

  await opens({ letters: { left: 0, most: 200, at_once: 100 } });
  await expect(at).toContainText("No more letters can go today.");
  await expect(button).toHaveCount(0);

  // More than can be written to at once are never marked to begin with.
  await opens({ letters: { left: 200, most: 200, at_once: 2 } });
  await expect(at.getByRole("checkbox", { checked: true })).toHaveCount(2);
  await at.getByRole("checkbox", { name: "Vera Holt" }).check();
  await expect(at).toContainText("2 at most can be marked at once.");
  await expect(button).toHaveCount(0);

  // Whoever may only read sees who, and no box.
  await opens({ letters: null });
  await expect(at.getByRole("list", { name: "Who has not come" })).toContainText("Dina Farouk");
  await expect(at.getByRole("checkbox")).toHaveCount(0);
  await expect(button).toHaveCount(0);
});

test("those not yet written to stand first, and none or some of them can be marked", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const all = Array.from({ length: 130 }, (_, n) => ({ name: `Many ${1001 + n}` }));
  await brought(hallkeep, all);
  await page.goto(`${home}/people?open=not-come`);
  const at = beside(page);
  await expect(at).toContainText("What goes out here is not there for invitations today.");
  await expect(at).not.toContainText("a letter whose link still works");
  await expect(at.getByRole("checkbox")).toHaveCount(100);
  await at.getByRole("button", { name: "Show the next 30" }).click();
  await expect(at.getByRole("checkbox")).toHaveCount(130);
  await at.getByRole("button", { name: "Mark none" }).click();
  await expect(at.getByRole("checkbox", { checked: true })).toHaveCount(0);
  await expect(at.getByRole("button", { name: /^Send/ })).toHaveCount(0);
  await at.getByRole("checkbox", { name: "Many 1003" }).check();
  await expect(at.getByRole("button", { name: "Send 1 letter" })).toBeVisible();
  await page.reload();
  await expect(at.getByRole("checkbox")).toHaveCount(100);
  await shown(page, "not-come-many");
  await at.getByRole("button", { name: "Send 100 letters" }).click();
  await expect(at.getByRole("heading", { name: "100 letters go out now" })).toBeFocused();
  await at.getByRole("button", { name: "Write to others" }).click();
  await expect(at).toContainText("100 of them have a letter whose link still works. 30 have none.");
  // No page of those who were written to stands before the rest.
  await expect(at.getByRole("checkbox", { checked: true })).toHaveCount(30);
  await expect(at.getByRole("checkbox")).toHaveCount(30);
  await shown(page, "not-come-next-day");
  await at.getByRole("button", { name: "Send 30 letters" }).click();
  await expect(at.getByRole("heading", { name: "30 letters go out now" })).toBeFocused();
});

test("a page from before somebody came as them asks what becomes of that, once it is opened again", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { home } = await northwind(hallkeep, page);
  const people = await brought(hallkeep, [{ name: "Bea Lindqvist" }]);
  await page.goto(`${home}/people?open=not-come`);
  await beside(page).getByRole("button", { name: "Send 1 letter" }).click();
  const link = await hallkeep.mailbox.link("bea.lindqvist@example.com");
  const context = await browser.newContext();
  const bea = await context.newPage();
  await Device.in(context, bea);
  await bea.goto(link);
  const question = bea.getByText("What should happen with how you signed in before?");
  await expect(question).toHaveCount(0);
  await hallkeep.database.begin(async (db) => {
    await db`SET LOCAL session_replication_role = replica`;
    await db`UPDATE known_elsewhere SET came_at = now() WHERE membership_id = ${people.get("Bea Lindqvist") ?? ""}`;
  });
  const make = bea.getByRole("button", { name: /Make your passkey/ });
  await make.click();
  await expect(bea.getByText("There is a question to answer first")).toBeVisible();
  await expect(make).not.toHaveAttribute("aria-disabled", "true");
  await shown(bea, "not-come-asks-now");
  await bea.getByRole("link", { name: "Open it again" }).click();
  await expect(question).toBeVisible();
  await bea.getByRole("radio", { name: /Remove it/ }).check();
  await make.click();
  await expect(bea).toHaveURL(`${hallkeep.address}/apps`);
  await context.close();
});

/** Refusal R41: the page gives no secret that the command refuses, and says the way on. */
test("an app that would know nobody again gets a new secret only by a tick", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const people = await brought(hallkeep, [{ name: "Bea Lindqvist" }, { name: "Carl Moreau" }]);
  const wiki = apps.get("wiki") ?? "";
  for (const person of people.values()) {
    await ask(page, hallkeep, "POST", "/access", { app: wiki, person });
  }
  await page.goto(`${home}/apps?open=app.${wiki}`);
  const dialog = page.getByRole("alertdialog");
  const make = dialog.getByRole("button", { name: "Yes, make a new secret" });
  const tick = dialog.getByRole("checkbox", { name: /It never was at the other login server/ });
  // Nobody is asked to try what the guide says not to try yet.
  await expect(page.getByText("knows nobody yet of those who came from another")).toBeVisible();
  await expect(page.getByText("let nobody open it from here, not even to try it")).toBeVisible();
  await expect(page.getByText(/Then sign in once under/)).toHaveCount(0);
  await shown(page, "app-knows-nobody");
  await page.getByRole("button", { name: "Make a new one" }).click();
  // Whoever moved nothing never sees it, so it is there only once it is refused.
  await expect(tick).toHaveCount(0);
  await make.click();
  await expect(dialog.getByText("ids_not_kept")).toBeVisible();
  await expect(dialog).toContainText("2 people came from another login server");
  await expect(dialog).toContainText("Ask whoever runs the move to keep the ids");
  await expect(dialog).not.toContainText("without_ids");
  await expect(make).toHaveAttribute("aria-disabled", "true");
  await shown(page, "secret-without-ids");
  // On a wide page the note stands under the words, and does not press them together.
  const says = await dialog.getByText("It never was at the other login server").boundingBox();
  expect(says?.height).toBeLessThan(60);
  // Whoever goes away and comes back has said nothing yet.
  await tick.check();
  await dialog.getByRole("button", { name: "Keep the one it has" }).click();
  await page.getByRole("button", { name: "Make a new one" }).click();
  await expect(tick).toHaveCount(0);
  await make.click();
  await expect(tick).not.toBeChecked();
  await tick.focus();
  await page.keyboard.press("Space");
  await make.click();
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  // When it knows some again it gets one, and the page says how many, as the command does.
  await page.getByRole("button", { name: "I have saved it" }).click();
  const bea = people.get("Bea Lindqvist") ?? "";
  await hallkeep.database`INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
    SELECT organization_id, ${wiki}, person_id, 'bea-there' FROM memberships WHERE id = ${bea}`;
  await page.reload();
  await page.getByRole("button", { name: "Make a new one" }).click();
  await make.click();
  await expect(page.getByText("it would know 1 again. No id is kept for 1")).toBeVisible();
  await shown(page, "secret-ids-missing");
});
