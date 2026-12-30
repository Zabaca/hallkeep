// What every run of scripts/try-app does: a Hallkeep set up by its owner, the app added to it by its
// template, what Hallkeep then says to put into the app, and the people.

import { execFileSync } from "node:child_process";
import { type Browser, type BrowserContext, expect, type Page } from "@playwright/test";
import { Device, linkIn, setUpAt } from "../device.ts";
import { compose as composeIn } from "../network.ts";

export const app = process.env.APP ?? "";
export const root = process.env.ROOT ?? "";
export const tries = process.env.TRIES ?? "";
export const hallkeep = "https://login.example.com";
export const appHost = process.env.APP_HOST ?? "";
export const appUrl = `https://${appHost}`;

/** The browser finds both hosts at the proxy, and takes its certificate. */
export const browserSettings = {
  ignoreHTTPSErrors: true,
  launchOptions: {
    args: [
      `--host-resolver-rules=MAP *.example.com 127.0.0.1:${process.env.PROXY_PORT}`,
      "--ignore-certificate-errors",
    ],
  },
};

const files = process.env.FILES?.split(" ") ?? [
  "compose.yaml",
  "tests/browser/apps/compose.yaml",
  `tests/browser/apps/${app}.yaml`,
];

/** `docker compose` on the files of this run. */
export function compose(...words: string[]): string {
  return composeIn(root, [...files.flatMap((file) => ["-f", file]), ...words]);
}

/** A program in a running container. */
export const inside = (service: string, ...words: string[]) => compose("exec", "-T", service, ...words);
export const insideAs = (user: string, service: string, ...words: string[]) =>
  compose("exec", "-T", "--user", user, service, ...words);

let key = "";

/** A command of Hallkeep's, with a key of the owner's. */
export const hk = (...words: string[]): string => hkWith({}, ...words);

/** The same with variables of its own. */
export function hkWith(variables: Record<string, string>, ...words: string[]): string {
  const all = Object.entries({ HALLKEEP_KEY: key, ...variables }).flatMap((one) => ["-e", one.join("=")]);
  return compose("exec", "-T", ...all, "hallkeep", "hallkeep", ...words);
}

export interface Person {
  page: Page;
  context: BrowserContext;
  email: string;
}

async function device(browser: Browser, email: string): Promise<Person> {
  const context = await browser.newContext(browserSettings);
  const page = await context.newPage();
  await Device.in(context, page);
  return { page, context, email };
}

/** Starts Hallkeep and the proxy, and gives the link to set it up with. */
export async function startHallkeep(): Promise<string> {
  compose("up", "--detach", "--wait", "--quiet-pull", "hallkeep", "proxy");
  let said = "";
  await expect
    .poll(() => {
      said = compose("logs", "--no-log-prefix", "hallkeep");
      return said;
    })
    .toContain("/setup/");
  return linkIn(said);
}

/** Starts Hallkeep and the proxy, and sets Hallkeep up as its owner, Robin Vega, whose address is
 * then said to be theirs, since apps are told no other. */
export async function setUpHallkeep(browser: Browser): Promise<Person> {
  const link = await startHallkeep();
  const owner = await device(browser, "robin@example.com");
  await setUpAt(link, owner.page);
  key = JSON.parse(compose("exec", "-T", "hallkeep", "hallkeep", "key", "create", "--owner", "--json")).secret;
  // A key is an agent's, which is handed no link of an invitation until a person says yes, and that is
  // not what is tried here.
  const alone = "UPDATE hallkeep.organizations SET agents_need_approval = false";
  compose("exec", "-T", "postgres", "psql", "--username=hallkeep", "--quiet", "-c", alone);
  hk("vouch", owner.email, "--yes");
  return owner;
}

/** Somebody else of the organization, with a passkey of their own, whom nothing is granted. */
export async function invite(browser: Browser, email: string, name: string): Promise<Person> {
  const person = await device(browser, email);
  await person.page.goto(linkIn(hk("person", "invite", email, "--hand-me-the-link")));
  // Asked where somebody had the address before.
  const isNew = person.page.getByRole("link", { name: /^I am new here/ });
  if ((await isNew.count()) > 0) {
    await isNew.click();
    // With its script, which makes the passkey.
    await person.page.waitForURL(/\?new$/, { waitUntil: "load" });
  }
  await person.page.getByLabel("Your name").fill(name);
  await person.page.getByRole("button", { name: "Make your passkey" }).click();
  await person.page.waitForURL("**/apps");
  hk("vouch", email, "--yes");
  return person;
}

/** At Hallkeep's sign-in page, when it shows: the passkey. */
export async function passkey(page: Page) {
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/sign-in`));
  await page.getByRole("button", { name: "Use your passkey" }).click();
}

/** That Hallkeep has turned them away from this app. */
export async function keptOut(page: Page) {
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/no-access`));
}

export interface Added {
  /** Each setting of the app, filled in, by the name of its field. */
  settings: Record<string, string>;
}

/** Adds the app to Hallkeep by its template and the app's address, as somebody who picks it does, gives
 * the owner access, and takes what Hallkeep says to put into the app. */
export function addApp(person: Person): Added {
  const answer = JSON.parse(hk("app", "add", "--template", app, "--blank", `app_url=${appUrl}`, "--json"));
  hk("access", "grant", "--app", app, "--person", person.email);
  const settings = answer.in_the_app.settings.map((one: { field: string; value: string }) => [one.field, one.value]);
  return { settings: Object.fromEntries(settings) };
}

/** Waits until an address of the app answers, asked from the browser. */
export async function answers(page: Page, path = "/") {
  await expect
    .poll(
      () =>
        page
          .goto(`${appUrl}${path}`)
          .then((answer) => answer?.status() ?? 0)
          .catch(() => 0),
      { timeout: 6 * 60_000, intervals: [2_000] },
    )
    .toBeLessThan(400);
}
