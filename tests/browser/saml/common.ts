// What scripts/test-saml-apps does with each program of others: it is connected to Hallkeep by SAML with the
// command alone, as an admin would, by what each says of itself at its own address.

import { type Browser, expect, type Page } from "@playwright/test";
import { appHost, appUrl, compose, hallkeep, hk, type Person, setUpHallkeep } from "../apps/common.ts";

interface Login {
  id: string;
  metadata_address: string;
  sign_in_address: string;
  keys: { id: string; state: "active" | "next" | "former"; certificate: { pem: string; fingerprint: string } }[];
}

/** What Hallkeep says of itself, to put into an app. */
export const login = () => JSON.parse(hk("saml", "show", "--json")) as Login;

/** A Hallkeep with its first key for SAML, which there is before any app, and the app beside it, once `settle` is through. */
export async function start(browser: Browser, settle = () => {}): Promise<Person> {
  const owner = await setUpHallkeep(browser);
  hk("saml", "new-key");
  const { id, metadata_address } = login();
  process.env.HALLKEEP_ISSUER = id;
  process.env.HALLKEEP_METADATA = metadata_address;
  settle();
  compose("up", "--detach", "--build", "--quiet-pull", "app");
  return owner;
}

/** Adds an app by the very command that `hallkeep saml read` prints for what the app says of itself there. */
export function add(name: string, metadata: string, ...more: string[]) {
  const said = hk("saml", "read", "--address", metadata);
  const command = said.split("\n").find((line) => line.trim().startsWith("hallkeep saml add NAME"));
  if (!command) throw new Error(`no command to add it with in: ${said}`);
  // Each value is one word in quotes, as a shell reads it.
  const words = command.trim().replaceAll("'", "").split(" ").slice(4);
  return { said, answer: hk("saml", "add", name, ...words, ...more) };
}

/** Does what a key may only ask for: the owner says yes to it, on the page that the command names. */
export async function allowed(owner: Person, ask: () => unknown) {
  let said = "";
  try {
    ask();
  } catch (error) {
    said = String(error);
  }
  const link = said.match(new RegExp(`${hallkeep}/approvals/\\S+`))?.[0];
  if (!link) throw new Error(`nothing waits for a yes: ${said}`);
  await owner.page.goto(link);
  await owner.page.getByRole("button", { name: /^Yes, / }).click();
  await expect(owner.page.getByText("It is done.")).toBeVisible();
}

export const give = (app: string, person: Person) => hk("access", "grant", "--app", app, "--person", person.email);

/** Forgets that somebody is in the app, and not that they are signed in to Hallkeep. */
export async function leaveApp(person: Person) {
  // Some set theirs for the host and what is below it, which is written with a dot before it.
  for (const domain of [appHost, `.${appHost}`]) await person.context.clearCookies({ domain });
  // With one left, whoever is "let in" next has only stayed.
  expect(await person.context.cookies(appUrl)).toEqual([]);
}

/** Opens an app from the page with a person's apps. */
export async function openFromMyApps(person: Person, title: string) {
  await person.page.goto(`${hallkeep}/apps`);
  await person.page.getByRole("link", { name: title }).click();
}

const keyThatIs = (state: "next" | "former" | "active") => login().keys.find((one) => one.state === state)?.id ?? "";

/**
 * Goes over to another certificate by itself, while apps that are there stay with the old one, and back once. The app
 * reads what Hallkeep says of itself while both certificates stand there. `others` are there as well, and go over last.
 */
export async function goesOverByItself(
  app: string,
  tellApp: () => unknown,
  getsIn: () => Promise<void>,
  others: string[] = [],
) {
  hk("saml", "new-key");
  hk("saml", "sign-with", keyThatIs("next"), "--apps-stay");
  // It has heard of nothing yet.
  await getsIn();
  await tellApp();
  await getsIn();
  hk("saml", "sign-with", keyThatIs("active"), "--app", app);
  await getsIn();
  hk("saml", "sign-with", keyThatIs("former"), "--app", app);
  await getsIn();
  expect(() => hk("saml", "end-key", keyThatIs("former"))).toThrow("saml_key_signs");
  for (const one of [app, ...others]) hk("saml", "sign-with", keyThatIs("active"), "--app", one);
  hk("saml", "end-key", keyThatIs("former"));
  await tellApp();
  await getsIn();
}

/**
 * Goes over to another certificate, twice. The first time as it should be done: the app is told of the next one
 * while the old one signs, then the next one signs, then the old one ends. The second time the app is told too
 * late, and has to let nobody in until it is: that it does is what the signature is for.
 */
export async function changesCertificate(tellApp: () => unknown, getsIn: () => Promise<void>, staysOut: () => Promise<void>) {
  hk("saml", "new-key");
  await tellApp();
  await getsIn();
  hk("saml", "sign-with", keyThatIs("next"));
  await getsIn();
  hk("saml", "end-key", keyThatIs("former"));
  await getsIn();

  hk("saml", "new-key");
  hk("saml", "sign-with", keyThatIs("next"));
  await staysOut();
  await tellApp();
  await getsIn();
}

/** An app that is turned off opens for nobody, and does again for the same people once it is turned on. */
export async function isTurnedOffAndOn(app: string, person: Person, open: () => Promise<unknown>, getsIn: () => Promise<void>) {
  hk("app", "change", app, "--enabled", "false");
  await leaveApp(person);
  await open();
  await expect(person.page.getByRole("heading", { level: 1 })).toHaveText(/ is turned off$/);
  expect(person.page.url()).toContain(`${hallkeep}/`);
  hk("app", "change", app, "--enabled", "true");
  await getsIn();
}

/** What the page at the app says, once somebody is there. */
export async function inTheApp(page: Page, path = "/"): Promise<string> {
  await expect(page).toHaveURL(`${appUrl}${path}`);
  return page.locator("body").innerText();
}
