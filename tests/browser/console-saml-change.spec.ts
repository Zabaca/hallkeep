// The page of an app with SAML: how it stands, and changing how it is connected.

import type { Locator, Page } from "@playwright/test";
import { ask, beside, held, northwind } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";
import { SamlApp } from "./saml-app.ts";

interface Shown {
  id: string;
  version: number;
  saml: {
    id: string;
    addresses: { address: string; number: number | null }[];
    naming: { from: string; format: string; within: string | null };
    attributes: { name: string; from: string }[];
    signed: string;
    checks_requests: boolean;
    answers_anyway: boolean;
    certificates: string[];
  };
}
const ID = "https://notes.example.com";

const add = (page: Page, hallkeep: Hallkeep, name: string, saml: object = {}) =>
  ask<Shown>(page, hallkeep, "POST", "/apps", {
    name,
    title: name[0]?.toUpperCase() + name.slice(1),
    saml: { id: ID, addresses: [{ address: `${ID}/${name}`, number: 1 }], ...saml },
  });
const connection = async (page: Page, hallkeep: Hallkeep, name: string) =>
  (await ask<Shown>(page, hallkeep, "GET", `/apps/${name}`)).saml;
/** By the keyboard: what comes in above moves the fold, and a click of the mouse in that moment is lost. */
const unfold = (fold: Locator) => fold.press("Enter");
const open = async (page: Page, home: string, app: { id: string }) => {
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await unfold(page.locator("details.advanced > summary"));
};
const look = (page: Page) => page.getByRole("button", { name: "See what this does" });
const does = (page: Page) => page.getByRole("region", { name: "What this does" });
const yes = (page: Page, what: string | RegExp) => does(page).getByRole("button", { name: what });
const itsId = (page: Page) => page.getByLabel("What the app calls itself", { exact: true });
const answers = (page: Page, nth = 1) =>
  page.getByLabel(`Where it takes answers, ${nth}`, { exact: true });
const saved = (page: Page, app = "Notes") => page.getByText(`How ${app} is connected is changed.`);

/** As if so many people had been sent there. */
const wereThere = (hallkeep: Hallkeep, app: string, people: string[]) =>
  hallkeep.database`INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
    SELECT m.organization_id, ${app}::uuid, ${ID}, saml_name(${app}::uuid, ${ID}, m.address_key::text), 1, m.person_id
    FROM memberships m WHERE m.id = ANY (${people}::uuid[])`;

test("nothing is changed before somebody saw what it does", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const naming = { from: "address", format: "unspecified", within: "north" };
  const attributes = [
    { name: "email", from: "address" },
    { name: "name", from: "name" },
  ];
  const notes = await add(page, hallkeep, "notes", { naming, attributes });
  const before = await connection(page, hallkeep, "notes");
  await open(page, home, notes);
  await expect(page.locator("details.advanced")).toContainText("13 settings");
  // Few apps ask for these, and the command changes them.
  await expect(beside(page)).toContainText(
    "Names are within north. Not changed here: hallkeep saml change notes --name-within",
  );
  await expect(beside(page)).toContainText("The kind of name is unspecified.");

  await look(page).click();
  await expect(page.getByText("Nothing is changed yet.")).toBeVisible();
  await page.getByRole("radio", { name: "The answer alone" }).check();
  await page.getByRole("button", { name: "Remove what it is told, 1" }).click();
  await look(page).click();
  await expect(does(page)).toBeFocused();
  await expect(does(page).getByRole("listitem")).toHaveCount(2);
  await expect(does(page)).toContainText(
    "The answer and what it says of the person will be The answer",
  );
  await expect(does(page)).toContainText("This counts from the next sign-in on.");
  expect(await connection(page, hallkeep, "notes")).toEqual(before);
  // What was looked at is what is saved, and nothing that is typed after.
  await page.getByRole("radio", { name: "What it says of the person alone" }).check();
  await expect(does(page)).toHaveCount(0);
  await look(page).click();
  await yes(page, "Leave it as it is").click();
  await expect(does(page)).toHaveCount(0);
  await expect(page.getByRole("radio", { name: /^The answer, and what it says/ })).toBeChecked();
  expect(await connection(page, hallkeep, "notes")).toEqual(before);

  await page.getByRole("radio", { name: "The answer alone" }).check();
  await page.getByLabel("People get in also where it asks for more than they have").check();
  await look(page).click();
  await expect(does(page)).toContainText('If "Notes" asks for a second step');
  await yes(page, "Yes, change how Notes is connected").click();
  await expect(saved(page)).toBeVisible();
  expect(await connection(page, hallkeep, "notes")).toEqual({
    ...before,
    signed: "answer",
    answers_anyway: true,
  });
});

test("people who would be somebody else there are counted, and somebody has to say that they saw it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes");
  await wereThere(hallkeep, notes.id, [
    people.get("Ana Duarte") ?? "",
    people.get("Sam Whitlock") ?? "",
  ]);
  await open(page, home, notes);
  await page.getByRole("radio", { name: /^An ID that never changes/ }).check();
  await look(page).click();
  const press = yes(page, "Yes, call people by an ID that never changes");
  await expect(does(page)).toContainText("Look in Notes at its own list of people first.");
  await expect(press).toBeDisabled();
  await does(page)
    .getByLabel(
      /^I have seen that 2 people whom the app knows would be called something else there/,
    )
    .check();
  await press.click();
  // It says so once more, with what is so now.
  await expect(beside(page)).toContainText(
    "2 people whom the app knows are called something else there",
  );
  expect((await connection(page, hallkeep, "notes")).naming).toMatchObject({
    from: "permanent_id",
    format: "persistent",
  });
});

test("a new address ends the word of another account, unless it is said again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes");
  const labs = await add(page, hallkeep, "labs");
  await open(page, home, labs);
  const app = beside(page);
  await expect(app).toContainText("This app calls itself the same, so the two count as one:");
  await app.getByRole("button", { name: "It is another account" }).click();
  const word = app.getByText("it was said that it is another account:");
  await expect(word.locator("..")).toBeFocused();
  await expect(app.getByRole("button", { name: "It is another account" })).toHaveCount(0);
  // The other one says so too.
  await open(page, home, notes);
  await expect(word).toBeVisible();

  await open(page, home, labs);
  await answers(page).fill(`${ID}/moved`);
  await look(page).click();
  await expect(does(page)).toContainText(
    "With this address the word ends that 1 other app is another account.",
  );
  await does(page).getByLabel("It is another account there").check();
  await expect(does(page)).not.toContainText("the word ends");
  await yes(page, "Yes, send people there").click();
  await expect(saved(page, "Labs")).toBeVisible();
  await expect(word).toBeVisible();
  await answers(page).fill(`${ID}/again`);
  await look(page).click();
  await yes(page, "Yes, send people there").click();
  await expect(app).toContainText(
    "With this address the word ended that 1 other app is another account.",
  );
  await expect(app).toContainText("so the two count as one:");

  // What was said of the app was said of this id.
  await app.getByRole("button", { name: "It is another account" }).click();
  await expect(word).toBeVisible();
  await itsId(page).fill("https://other.example.com");
  await look(page).click();
  await expect(app.getByRole("alert")).toContainText("The app keeps its id");
  await expect(app.getByRole("alert")).toContainText("Take those ids from the people first.");
});

test("a change that somebody else made meanwhile is looked at again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes");
  await open(page, home, notes);
  await page.getByRole("radio", { name: "The answer alone" }).check();
  await look(page).click();
  await expect(does(page)).toBeVisible();
  await ask(page, hallkeep, "PATCH", "/apps/notes", { saml: { answers_anyway: true } });
  await yes(page, "Yes, change how Notes is connected").click();
  await expect(page.getByText("The app was changed meanwhile.")).toBeVisible();
  expect((await connection(page, hallkeep, "notes")).signed).toBe("both");
  await look(page).click();
  await yes(page, "Yes, change how Notes is connected").click();
  await expect(saved(page)).toBeVisible();
  expect(await connection(page, hallkeep, "notes")).toMatchObject({
    signed: "answer",
    answers_anyway: true,
  });
});

test("reading its metadata again fills in what is new, and its certificates are its own", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // Any certificate does: here one of ours.
  const certificate = async () => {
    await ask(page, hallkeep, "POST", "/saml/keys");
    const { keys } = await ask<{
      keys: { id: string; active?: boolean; certificate: { pem: string; fingerprint: string } }[];
    }>(page, hallkeep, "GET", "/saml");
    return keys.map((one) => one.certificate);
  };
  await certificate();
  const [one, two] = await certificate();
  if (one === undefined || two === undefined) throw new Error("there are not two certificates");
  const notes = await add(page, hallkeep, "notes", {
    certificates: [one.pem],
    checks_requests: true,
  });
  await open(page, home, notes);
  await expect(beside(page)).toContainText(one.fingerprint);
  const pem = two.pem.replace(/-----[^-]+-----|\s/g, "");
  const metadata =
    `<EntityDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata" entityID="${ID}">` +
    '<SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">' +
    '<KeyDescriptor use="signing"><KeyInfo xmlns="http://www.w3.org/2000/09/xmldsig#"><X509Data>' +
    `<X509Certificate>${pem}</X509Certificate></X509Data></KeyInfo></KeyDescriptor>` +
    '<AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" ' +
    `Location="${ID}/new" index="7"/></SPSSODescriptor></EntityDescriptor>`;
  await page.getByText("Read its metadata again").click();
  await page.getByLabel("Its metadata: the link, or the text of the file").fill(metadata);
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(answers(page)).toHaveValue(`${ID}/new`);
  await look(page).click();
  // It does not say what it wants people to be called, so that is left alone.
  await expect(does(page).getByRole("listitem")).toHaveCount(2);
  await expect(does(page)).toContainText(`${ID}/new (its number 7)`);
  await yes(page, "Yes, change how Notes is connected").click();
  await expect(saved(page)).toBeVisible();
  expect(await connection(page, hallkeep, "notes")).toMatchObject({
    addresses: [{ address: `${ID}/new`, number: 7 }],
    certificates: [two.fingerprint],
    checks_requests: true,
  });
  await page.getByRole("button", { name: `Take out ${two.fingerprint}` }).click();
  await page.getByLabel("Its requests have to be signed").uncheck();
  await look(page).click();
  await yes(page, "Yes, change how Notes is connected").click();
  await expect(saved(page)).toBeVisible();
  expect(await connection(page, hallkeep, "notes")).toMatchObject({
    certificates: [],
    checks_requests: false,
  });
});

test("the page says who was last sent there, and never that they got in", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "DELETE", "/apps/wiki");
  const wiki = await SamlApp.add(hallkeep);
  const app = await ask(page, hallkeep, "GET", "/apps/wiki");
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await expect(beside(page)).toContainText("Nobody of Northwind Dental has been sent to Wiki, as far as the log goes back.");
  await expect(page.getByRole("link", { name: "Open Wiki" })).toHaveCount(0);

  // Without access they are stopped here, and it says what mends it.
  await page.goto(wiki.address);
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await expect(beside(page)).toContainText("A sign-in to Wiki stopped here, today at");
  hallkeep.run("vouch", "robin@example.com", "--yes");
  await beside(page).getByRole("button", { name: "Give yourself access" }).click();
  const link = await page.getByRole("link", { name: "Open Wiki" }).getAttribute("href");
  await page.goto(`${hallkeep.address}${new URL(link ?? "").pathname}`);
  await expect.poll(() => wiki.answers).toBe(1);
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await expect(beside(page)).toContainText("Robin Vega was the last of Northwind Dental who was sent to Wiki, today at");
  await expect(beside(page)).toContainText("Only Wiki knows whether it let them in.");

  // Robin's address is what Wiki calls Ana now, and there are two ways on.
  const { saml } = await ask<Shown>(page, hallkeep, "GET", "/apps/wiki");
  const db = hallkeep.database;
  const ana = people.get("Ana Duarte") ?? "";
  await db`DELETE FROM saml_names WHERE app_id = ${app.id}::uuid`;
  await db`INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
    SELECT m.organization_id, ${app.id}::uuid, ${saml.id},
      saml_name(${app.id}::uuid, ${saml.id}, 'robin@example.com'), 1, m.person_id
    FROM memberships m WHERE m.id = ${ana}::uuid`;
  await page.goto(wiki.address);
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await expect(beside(page)).toContainText("A sign-in to Wiki stopped here, today at");
  await expect(beside(page)).toContainText("is what it calls Ana Duarte");
  await expect(beside(page)).toContainText("give them that name, with the command below");
  await expect(beside(page)).toContainText("make an id for Robin Vega in Wiki that nobody had");
  const command = beside(page).locator("code", { hasText: "hallkeep saml give-id wiki --person" });
  await expect(command.filter({ hasText: "--was" })).toContainText(`--id-there ID --was ${ana}`);
  await db`DELETE FROM saml_names WHERE app_id = ${app.id}::uuid`;
  await page.goto(wiki.address);
  await expect.poll(() => wiki.answers).toBe(2);

  // What anybody can send in its name says nothing against it.
  wiki.wants = "https://elsewhere.example.com/acs";
  await page.goto(wiki.address);
  await page.goto(`${home}/apps?open=app.${app.id}`);
  await expect(beside(page)).toContainText("Robin Vega was the last of Northwind Dental who was sent to Wiki");
  await expect(beside(page)).not.toContainText("stopped here");
  await beside(page).getByText("A request in its name was refused since, today at").click();
  await expect(beside(page)).toContainText("leave this as it is. Nothing is broken by it.");
  wiki.stop();
});

test("whoever may read the log gets to the trial of this very app, with access to it or without", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes");
  await add(page, hallkeep, "ledger", { id: "https://ledger.example.com" });
  hallkeep.manage();
  hallkeep.run("vouch", "robin@example.com", "--yes");
  const link = page.getByRole("link", { name: "See what Notes would be told of you" });
  const tried = async (title: string) => {
    await page.goto(`${home}/apps?open=app.${notes.id}`);
    const opened = page.waitForEvent("popup");
    await link.press("Enter");
    const trial = await opened;
    await expect(trial.getByRole("heading", { level: 1 })).toHaveText(title);
    await expect(trial.getByText(`${ID}/notes`, { exact: true })).toBeVisible();
    await trial.close();
  };
  await tried("Notes does not open for you yet");
  hallkeep.run("access", "grant", "--app", "notes", "--person", "robin@example.com");
  await tried("Notes opens for you");
  // It was a trial: nobody was sent there by it.
  await page.reload();
  await expect(beside(page)).toContainText("Nobody of Northwind Dental has been sent to Notes");

  // Whoever may not read the log would be told no there, so they are not sent.
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) {
      one.permissions = one.permissions.filter((may: string) => may !== "read_audit_log");
    }
    await route.fulfill({ response: answer, json: me });
  });
  await page.reload();
  await expect(page.getByRole("link", { name: "Open Notes" })).toBeVisible();
  await expect(link).toHaveCount(0);
});

test("whoever another organization sent there is nothing that the page says", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "DELETE", "/apps/wiki");
  const wiki = await SamlApp.add(hallkeep);
  const app = await ask(page, hallkeep, "GET", "/apps/wiki");
  hallkeep.run("vouch", "robin@example.com", "--yes");
  // Robin has it through Southwind alone.
  const db = hallkeep.database;
  const south = crypto.randomUUID();
  await db`INSERT INTO organizations (id, name, title) VALUES (${south}, 'southwind', 'Southwind')`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
    SELECT gen_random_uuid(), ${south}, person_id, name, address, true FROM memberships WHERE name = 'Robin Vega'`;
  await db`INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
    SELECT organization_id, id, ${south} FROM apps WHERE id = ${app.id}::uuid`;
  await db`INSERT INTO access (id, organization_id, app_id, membership_id)
    SELECT gen_random_uuid(), ${south}, ${app.id}::uuid, id FROM memberships WHERE organization_id = ${south}`;
  const says = async () => {
    await page.goto(`${home}/apps?open=app.${app.id}`);
    await expect(beside(page)).toContainText("Nobody of Northwind Dental has been sent to Wiki");
    // All of the page is there, down to whom it can be opened to.
    await expect(beside(page)).toContainText("Front desk");
    await page.waitForLoadState("networkidle");
    await expect(page.locator(".skeleton")).toHaveCount(0);
    return beside(page).innerText();
  };
  const before = await says();
  await page.goto(wiki.address);
  await expect.poll(() => wiki.answers).toBe(1);
  expect(await says()).toBe(before);
  wiki.stop();
});

test("who was there before is named, and whoever may only look is offered no change", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes");
  await page.goto(`${home}/apps?open=app.${notes.id}`);
  await unfold(page.getByText("Was somebody in Notes before?"));
  await expect(beside(page)).toContainText("Nobody was given one yet");
  await ask(page, hallkeep, "POST", "/apps/notes/saml/people", {
    person: people.get("Ana Duarte"),
    id_there: "ana.d",
  });
  await page.reload();
  await unfold(page.getByText("Was somebody in Notes before?"));
  await expect(
    page.getByRole("list", { name: "Who has the ID that they had before" }),
  ).toContainText(/Ana Duarte\s+ana\.d/);
  await expect(beside(page)).toContainText(
    "hallkeep saml give-id notes --person ADDRESS --id-there ID",
  );

  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) {
      one.permissions = one.permissions.filter((may: string) => may !== "manage_apps");
    }
    await route.fulfill({ response: answer, json: me });
  });
  await open(page, home, notes);
  await expect(page.getByLabel("How it is connected")).toContainText(`${ID}/notes`);
  await expect(look(page)).toHaveCount(0);
  await expect(itsId(page)).toHaveCount(0);
});

test("changing it fits a phone and a desk, light and dark, by keyboard", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const notes = await add(page, hallkeep, "notes", {
    naming: { from: "address", within: "north" },
  });
  await add(page, hallkeep, "labs");
  await wereThere(hallkeep, notes.id, [people.get("Ana Duarte") ?? ""]);
  await open(page, home, notes);
  await page.getByRole("radio", { name: /^An ID that never changes/ }).check();
  await answers(page).fill(`${ID}/a-longer-address-than-there-was-before/that-does-not-fit`);
  await look(page).click();
  await expect(does(page)).toBeFocused();
  for (const width of [360, 1440]) {
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await held(page, "saml-change", `${width}-${colorScheme}`, true);
    }
  }
  await byKeyboard(page, "changing an app with SAML", "main");
});
