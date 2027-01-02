// Adding an app that no template knows and that trusts a certificate.

import type { Page } from "@playwright/test";
import { ask, beside, held, northwind, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

test.use({ permissions: ["clipboard-read", "clipboard-write"] });

interface Login {
  id: string;
  metadata_address: string;
  sign_in_address: string;
  keys: { certificate: { pem: string } }[];
}
interface Made {
  id: string;
  title: string;
  grants: number;
  launch_address: string | null;
  saml: {
    id: string;
    addresses: { address: string; number: number | null }[];
    naming: { from: string; format: string };
    attributes: { name: string; from: string }[];
    signed: string;
    checks_requests: boolean;
    answers_anyway: boolean;
    certificates: string[];
  };
}

/** What an app says of itself. */
const metadata = ({
  id = "https://handbook.example.com",
  names = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent",
  signs = false,
  addresses = ["https://handbook.example.com/saml"],
} = {}) =>
  `<EntityDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata" entityID="${id}">` +
  `<SPSSODescriptor AuthnRequestsSigned="${signs}" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">` +
  `<NameIDFormat>${names}</NameIDFormat>` +
  addresses
    .map(
      (one, at) =>
        `<AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="${one}" index="${at + 3}"/>`,
    )
    .join("") +
  "</SPSSODescriptor></EntityDescriptor>";

const itsId = (page: Page) => page.getByLabel("What the app calls itself", { exact: true });
const answers = (page: Page, nth = 1) => page.getByLabel(`Where it takes answers, ${nth}`, { exact: true });
const add = (page: Page) => page.getByRole("button", { name: "Add the app" });
const which = (page: Page) => page.getByRole("group", { name: "Which is it?" });
const read = async (page: Page, pasted: string) => {
  await page.getByLabel("Its metadata: the link, or the text of the file").fill(pasted);
  await page.getByRole("button", { name: "Read it" }).click();
};
const copied = async (page: Page, what: string) => {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
};
const names = async (page: Page, hallkeep: Parameters<typeof ask>[1]) =>
  (await ask<{ items: { name: string }[] }>(page, hallkeep, "GET", "/apps?limit=200")).items.map((one) => one.name);

test("an app is added by what it says of itself, and its page then says what to do", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await page.getByLabel("Which app is it?").fill("Handbook");
  // Nobody has to know which of the two ways it is.
  await expect(page.getByText("or with SAML.")).toBeVisible();
  await page.getByRole("button", { name: /^App Any app with SAML/ }).click();
  await expect(title(page)).toHaveText("Add an app with SAML");
  await expect(page.getByLabel("What is it called?")).toHaveValue("Handbook");
  await expect(beside(page).getByRole("heading", { level: 2 })).toHaveText([
    "1. Put these into the app",
    "2. Tell Hallkeep about the app",
  ]);
  await expect(beside(page)).toContainText("Until the app is added here, step 2, every sign-in from it is refused");

  await page.getByText("It asks for them one at a time").click();
  await page.getByRole("button", { name: "Make the certificate" }).click();
  await expect(page.getByText("The certificate is made.")).toBeFocused();
  const login = await ask<Login>(page, hallkeep, "GET", "/saml");
  expect(await copied(page, "Metadata address")).toBe(login.metadata_address);
  expect(await copied(page, "Entity ID, or issuer")).toBe(login.id);
  expect(await copied(page, "Sign-in address, or SSO URL")).toBe(login.sign_in_address);
  expect(await copied(page, "Certificate")).toBe(login.keys[0]!.certificate.pem);
  // Some want a file, and it is the same.
  const saving = page.waitForEvent("download");
  await page.getByRole("link", { name: "Save Certificate as a file" }).click();
  const file = await saving;
  expect(file.suggestedFilename()).toBe("hallkeep-certificate.pem");
  const lines: Buffer[] = [];
  for await (const part of await file.createReadStream()) lines.push(part as Buffer);
  expect(Buffer.concat(lines).toString()).toBe(login.keys[0]!.certificate.pem);

  await read(page, metadata({ signs: true }));
  const found = beside(page).locator(".found");
  await expect(found).toContainText("Read from what you pasted. Nothing is saved yet.");
  await expect(found).toContainText("It calls itself https://handbook.example.com.");
  await expect(found).toContainText("https://handbook.example.com/saml, with who they are. Look at this address");
  await expect(found).toContainText("It asks for an ID that never changes.");
  await expect(found).toContainText("It says that it signs its requests. Hallkeep does not check that unless");
  expect(await names(page, hallkeep)).not.toContain("handbook");
  await expect(itsId(page)).toHaveValue("https://handbook.example.com");
  await expect(answers(page)).toHaveValue("https://handbook.example.com/saml");
  await expect(answers(page)).toHaveAccessibleDescription(/calls this address 3/);
  await expect(page.getByRole("radio", { name: /^An ID that never changes/ })).toBeChecked();
  await expect(page.locator("details.advanced")).toContainText("6 settings, all as usual");

  // Gone to look into the app and back, all of it is there.
  await page.getByRole("link", { name: "People", exact: true }).first().click();
  await expect(title(page)).toContainText("people");
  await page.goBack();
  await expect(itsId(page)).toHaveValue("https://handbook.example.com");
  await expect(page.getByLabel("What is it called?")).toHaveValue("Handbook");
  await add(page).click();

  await expect(title(page)).toHaveText("Handbook");
  const app = beside(page);
  await expect(app).toContainText("Handbook is added here, so it can be tried now.");
  await expect(app).toContainText("only after that confirm or require it for everybody there");
  expect(await copied(page, "Metadata address")).toBe(login.metadata_address);
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/handbook");
  expect(made).toMatchObject({ title: "Handbook", grants: 1, launch_address: null });
  expect(made.saml).toMatchObject({
    id: "https://handbook.example.com",
    addresses: [{ address: "https://handbook.example.com/saml", number: 3 }],
    naming: { from: "permanent_id", format: "persistent" },
    // Some refuse an answer that says nothing more than who it is.
    attributes: [
      { name: "email", from: "address" },
      { name: "name", from: "name" },
    ],
    signed: "both",
    checks_requests: false,
    answers_anyway: false,
  });
  // Later it is one line, until somebody needs it.
  await page.reload();
  await expect(app.getByText("Put these into Handbook")).toBeVisible();
  await expect(app.getByRole("button", { name: "Copy Metadata address" })).toBeHidden();
  await app.getByText("Put these into Handbook").click();
  expect(await copied(page, "Metadata address")).toBe(login.metadata_address);
});

test("two values that are typed are enough, and what is rare is under Advanced", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await page.getByLabel("What is it called?").fill("Wiki");
  await add(page).click();
  await expect(itsId(page)).toBeFocused();
  await expect(page.getByText("Say what the app calls itself.")).toBeVisible();
  await itsId(page).fill("handbook");
  await add(page).click();
  await expect(answers(page)).toBeFocused();
  // One is needed, and any more can go again.
  await expect(page.getByRole("button", { name: "Remove Where it takes answers 1" })).toHaveCount(0);
  await answers(page).fill("handbook.example.com/saml");
  await page.getByRole("button", { name: "Add another" }).click();
  await expect(answers(page, 2)).toBeFocused();
  await page.keyboard.type("javascript:alert(1)");
  await add(page).click();
  await expect(answers(page, 2)).toBeFocused();
  await expect(answers(page, 2)).toHaveAttribute("aria-invalid", "true");
  // What the API says of the list as a whole is said, though no field is about it.
  await answers(page, 2).fill("https://handbook.example.com/saml");
  await add(page).click();
  await expect(beside(page).getByRole("alert")).toContainText("The app has the same address twice.");
  await page.getByRole("button", { name: "Remove Where it takes answers 2" }).click();

  // Loaded again, what was typed is there.
  await page.reload();
  await expect(page.getByLabel("What is it called?")).toHaveValue("Wiki");
  await expect(answers(page)).toHaveValue("handbook.example.com/saml");

  // There is one that is called so. The name is what was typed, so it is said there.
  await add(page).click();
  await expect(page.getByLabel("What is it called?")).toBeFocused();
  await expect(page.getByText("Another app is called this already.")).toBeVisible();
  await page.getByLabel("What is it called?").fill("Handbook");

  const advanced = page.locator("details.advanced");
  await advanced.locator("summary").click();
  await page.getByLabel("What the app calls it, 1", { exact: true }).fill("mail");
  await page.getByRole("button", { name: "Something else" }).click();
  await expect(page.getByLabel("What the app calls it, 3", { exact: true })).toBeFocused();
  await page.keyboard.type("urn:example:team=1");
  await page.getByLabel("What it is, 3", { exact: true }).selectOption({ label: "their groups" });
  await page.getByRole("button", { name: "Remove what it is told, 2" }).click();
  await page.getByRole("radio", { name: "The answer alone" }).check();
  await page.getByLabel("People get in also where it asks for more than they have").check();
  await page.getByLabel("Its requests have to be signed").check();
  await expect(advanced).toContainText("4 not the usual");
  // What a certificate is, the API knows.
  await page.getByLabel("The certificates that it signs with").fill("not one");
  await add(page).click();
  await expect(page.getByLabel("The certificates that it signs with")).toBeFocused();
  await page.getByLabel("Its requests have to be signed").uncheck();
  await add(page).click();
  await expect(title(page)).toHaveText("Handbook");
  const { saml } = await ask<Made>(page, hallkeep, "GET", "/apps/handbook");
  expect(saml).toMatchObject({
    id: "handbook",
    addresses: [{ address: "https://handbook.example.com/saml", number: null }],
    naming: { from: "address", format: "email" },
    attributes: [
      { name: "mail", from: "address" },
      { name: "urn:example:team=1", from: "groups" },
    ],
    signed: "answer",
    checks_requests: false,
    answers_anyway: true,
    certificates: [],
  });
});

test("what is wrong with what an app says is said, and what was typed stays", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  const login = await ask<Login>(page, hallkeep, "GET", "/saml");
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await page.getByLabel("What is it called?").fill("Handbook");
  await itsId(page).fill("https://typed.example.com");
  await answers(page).fill("https://typed.example.com/saml");
  const wrong = beside(page).getByRole("alert");

  await page.getByRole("button", { name: "Read it" }).click();
  await expect(wrong).toContainText("Paste the file's text or the link first.");
  await read(page, "<EntityDescriptor");
  await expect(wrong).toContainText("The app's id and its address can be typed too.");
  // Nobody answers there.
  await read(page, "https://127.0.0.1:9/metadata");
  await expect(wrong).toContainText("Open the link yourself and paste what is there, or type the two values below.");
  // People take the one for the other, in both places.
  for (const ours of [login.metadata_address, metadata({ id: login.id })]) {
    await read(page, ours);
    await expect(wrong).toContainText("This is Hallkeep's own.");
  }
  await expect(itsId(page)).toHaveValue("https://typed.example.com");
  await itsId(page).fill(login.id);
  await add(page).click();
  await expect(itsId(page)).toBeFocused();
  await expect(page.getByText("This is Hallkeep's own.")).toHaveCount(2);
  await itsId(page).fill("https://typed.example.com");
  await answers(page).fill(login.sign_in_address);
  await add(page).click();
  await expect(answers(page)).toBeFocused();
  expect(await names(page, hallkeep)).not.toContain("handbook");

  // A kind of name that is not made here is taken with a warning.
  await read(page, metadata({ names: "urn:oasis:names:tc:SAML:2.0:nameid-format:transient" }));
  await expect(beside(page).locator(".found")).toContainText("If it asks for that, nobody gets in.");
  await expect(beside(page).locator(".found")).toContainText("Have the app ask for emailAddress or persistent");
  await read(page, metadata({ addresses: ["https://a.example.com/saml", "https://b.example.com/saml"] }));
  await expect(beside(page).locator(".found")).toContainText("one of 2 addresses");
  await expect(answers(page, 2)).toHaveValue("https://b.example.com/saml");
});

test("an app that calls itself what another does is not added before somebody says whether it is one", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const id = "https://chat.example.com";
  const first = await ask(page, hallkeep, "POST", "/apps", {
    name: "chat",
    title: "Chat",
    saml: { id, addresses: [{ address: `${id}/one` }] },
  });
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await page.getByLabel("What is it called?").fill("Labs chat");
  await read(page, metadata({ id, addresses: [`${id}/two`] }));
  // Asked at once, with neither answer chosen.
  await expect(which(page)).toBeVisible();
  await expect(which(page).getByRole("radio", { checked: true })).toHaveCount(0);
  await expect(beside(page)).toContainText("An app that is here calls itself the same:");
  await add(page).click();
  await expect(which(page).getByRole("radio").first()).toBeFocused();
  await expect(page.getByText("Say whether it is the same account.")).toBeVisible();
  expect(await names(page, hallkeep)).not.toContain("labs-chat");

  // Another id is no question, and what was answered for one is not answered for the next.
  await which(page).getByRole("radio", { name: /^Another account there/ }).check();
  await itsId(page).fill("https://other.example.com");
  await expect(which(page)).toHaveCount(0);
  await itsId(page).fill(id);
  await itsId(page).press("Tab");
  await expect(which(page).getByRole("radio", { checked: true })).toHaveCount(0);

  await which(page).getByRole("radio", { name: /^The same account/ }).check();
  await expect(which(page)).toContainText("the app has to say where it takes the answer");
  await answers(page).fill(`${id}/one`);
  await add(page).click();
  await expect(page.getByText("An app with the same id is here already with this address.")).toBeVisible();
  await answers(page).fill(`${id}/two`);
  await which(page).getByRole("radio", { name: /^Another account there/ }).check();
  await add(page).click();
  await expect(title(page)).toHaveText("Labs chat");
  await expect(beside(page)).toContainText("which can be taken for the app Chat, as another account there");
  // It leads to the one that is here, too.
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await itsId(page).fill(id);
  await itsId(page).press("Tab");
  await expect(beside(page)).toContainText("2 apps that are here call themselves the same:");
  await beside(page).getByRole("button", { name: "App Chat" }).click();
  await expect(page).toHaveURL(new RegExp(`open=app.${first.id}`));
});

test("the certificate that others made or changed meanwhile is the one that is shown", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  const make = page.getByRole("button", { name: "Make the certificate" });
  await expect(make).toBeVisible();
  const keys = async () => (await ask<{ keys: { id: string }[] }>(page, hallkeep, "GET", "/saml")).keys;
  await ask(page, hallkeep, "POST", "/saml/keys");
  const theirs = await keys();
  await make.click();
  await expect(page.getByText("The certificate is made.")).toBeFocused();
  expect((await keys()).map((one) => one.id)).toEqual(theirs.map((one) => one.id));
  const two = page.getByText("Your organization has two certificates at the moment.");
  await expect(two).toHaveCount(0);

  await ask(page, hallkeep, "POST", "/saml/keys");
  expect(await keys()).toHaveLength(2);
  await page.reload();
  await expect(two).toBeVisible();

  // One that does not open is said by the API, and there is nothing to copy.
  await page.route("**/api/v1/organizations/*/saml", async (route) => {
    const answer = await route.fetch();
    const said = await answer.json();
    const notes = [{ code: "saml_key_closed", detail: "It does not open.", fix: "Go over to the other." }];
    const keys = said.keys.map((one: object) => ({ ...one, certificate: null }));
    await route.fulfill({ response: answer, json: { ...said, keys, notes } });
  });
  await page.reload();
  await expect(page.getByText("It does not open. Go over to the other.")).toBeVisible();
  await page.getByText("It asks for them one at a time").click();
  await expect(page.getByRole("button", { name: "Copy Sign-in address, or SSO URL" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy Certificate" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Save Certificate as a file" })).toHaveCount(0);
});

test("it fits a phone and a desk, light and dark, by keyboard", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  const id = "https://chat.example.com";
  await ask(page, hallkeep, "POST", "/apps", {
    name: "chat",
    title: "Chat",
    saml: { id, addresses: [{ address: `${id}/one` }] },
  });
  const see = async (name: string) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, `any-saml-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  };
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await expect(title(page)).toHaveText("Add an app with SAML");
  await page.getByText("It asks for them one at a time").click();
  await see("empty");
  await page.getByLabel("What is it called?").fill("Labs chat");
  await read(page, metadata({ id, signs: true, addresses: [`${id}/two`] }));
  await expect(which(page)).toBeVisible();
  await page.locator("details.advanced > summary").click();
  await page.getByLabel("Its requests have to be signed").check();
  await add(page).click();
  await expect(page.getByText("Say whether it is the same account.")).toBeVisible();
  await see("filled");
  await byKeyboard(page, "adding any app with SAML", "main");
  await which(page).getByRole("radio", { name: /^Another account there/ }).check();
  await page.getByLabel("Its requests have to be signed").uncheck();
  await itsId(page).focus();
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Labs chat");
  await see("added");
});

test("a file that says nothing of names or certificates leaves what was chosen and pasted", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await page.getByLabel("What is it called?").fill("Handbook");
  const permanent = page.getByRole("radio", { name: /^An ID that never changes/ });
  await permanent.check();
  await page.locator("details.advanced > summary").click();
  const checks = page.getByLabel("Its requests have to be signed");
  await checks.check();
  const certificates = page.getByLabel("The certificates that it signs with");
  await certificates.fill("what was pasted");
  const said =
    '<EntityDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata" entityID="https://handbook.example.com">' +
    '<SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><AssertionConsumerService ' +
    'Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="https://handbook.example.com/saml" index="0"/>' +
    "</SPSSODescriptor></EntityDescriptor>";
  await page.getByLabel("Its metadata: the link, or the text of the file").fill(said);
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(page.locator(".found")).toContainText("does not say which kind of name");
  await expect(permanent).toBeChecked();
  await expect(certificates).toHaveValue("what was pasted");
  await checks.uncheck();
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(title(page)).toHaveText("Handbook");
  const { saml } = await ask<{ saml: object }>(page, hallkeep, "GET", "/apps/handbook");
  expect(saml).toMatchObject({ naming: { from: "permanent_id", format: "persistent" } });
});

test("what is pasted for the metadata and is something else is called what it is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // Stands in for the API where an app would have to be reached over https.
  const sent: unknown[] = [];
  await page.route("**/api/v1/organizations/*/saml/metadata", async (route) => {
    sent.push(route.request().postDataJSON());
    const detail = "It has a DOCTYPE, which nothing in SAML needs and which can make a reader do harm.";
    const faults = [{ field: "address", code: "value_wrong", detail, fix: "Open it." }];
    await route.fulfill({
      status: 400,
      contentType: "application/problem+json",
      json: { code: "request_wrong", title: "The request cannot be taken as it is", detail: "", faults },
    });
  });
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  const wrong = beside(page).getByRole("alert");
  for (const [pasted, called] of [
    ["<!DOCTYPE html>\n<html><head><title>Sign in</title></head></html>", "This is a web page"],
    ["-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----", "This is a certificate"],
    ['{"entityID": "https://handbook.example.com"}', "This is JSON"],
    ["-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----", "This is a private key"],
  ] as const) {
    await read(page, pasted);
    await expect(wrong).toContainText(`${called}, and not the metadata.`);
    await expect(wrong).toContainText("call its metadata, or type the values here yourself.");
  }
  expect(sent).toEqual([]);
  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 900 });
    await held(page, "any-saml-not-metadata", `${width}-${colorScheme}`, true);
  }

  // A link without its https:// gets it, and what stands behind this one is a page to sign in.
  await read(page, "handbook.example.com/metadata");
  await expect(wrong).toContainText("The link gives a web page, such as a page to sign in, and not the metadata.");
  await expect(wrong).toContainText("Open the link yourself, signed in to the app, and paste the file's text.");
  expect(sent).toEqual([{ address: "https://handbook.example.com/metadata" }]);
});

test("what is wrong with an address or with what the app is told stands at its field", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  await page.getByLabel("What is it called?").fill("Handbook");
  await itsId(page).fill("handbook");
  for (const [address, said] of [
    ["https://handbook.example.com/saml#done", "Take out the # and what follows it"],
    ["https://robin@handbook.example.com/saml", "Take out what stands before the @"],
  ] as const) {
    await answers(page).fill(address);
    await add(page).click();
    await expect(answers(page)).toBeFocused();
    await expect(answers(page)).toHaveAttribute("aria-invalid", "true");
    await expect(answers(page)).toHaveAccessibleDescription(new RegExp(said));
  }
  await answers(page).fill("https://handbook.example.com/saml");

  const advanced = page.locator("details.advanced");
  await advanced.locator("summary").click();
  const second = page.getByLabel("What the app calls it, 2", { exact: true });
  await second.fill("email");
  await advanced.locator("summary").click();
  await expect(second).toBeHidden();
  await add(page).click();
  await expect(second).toBeFocused();
  await expect(second).toHaveAccessibleDescription(/told something by this name already/);
  await expect(beside(page)).not.toContainText("or its metadata, as it stands there");
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await page.setViewportSize({ width: 360, height: 780 });
  await held(page, "any-saml-at-its-field", "360-dark", true);
});

test("what one file filled in goes with the next, and what was set by hand stays", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.any-saml`);
  const permanent = page.getByRole("radio", { name: /^An ID that never changes/ });
  const found = beside(page).locator(".found");
  await read(page, metadata({ id: "https://one.example.com" }));
  await expect(permanent).toBeChecked();
  await page.locator("details.advanced > summary").click();
  await page.getByLabel("Its requests have to be signed").check();
  const certificates = page.getByLabel("The certificates that it signs with");
  await certificates.fill("set by hand");

  // Loaded again, it is still known what the file put there.
  await page.reload();
  // This one takes any kind of name.
  await read(
    page,
    metadata({
      id: "https://two.example.com",
      names: "urn:oasis:names:tc:SAML:1.1:nameid-format:unspecified",
    }),
  );
  await expect(found).toContainText("It takes any kind of name.");
  await expect(found).not.toContainText("email address");
  await expect(itsId(page)).toHaveValue("https://two.example.com");
  await expect(permanent).not.toBeChecked();
  await page.locator("details.advanced > summary").click();
  await expect(certificates).toHaveValue("set by hand");
});
