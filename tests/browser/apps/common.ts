// What every run of scripts/try-app does: a Hallkeep set up by its owner, the app added to it as its
// template says, the values that the template says to put into the app, and the people.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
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

const files = ["compose.yaml", "tests/browser/apps/compose.yaml", `tests/browser/apps/${app}.yaml`];

/** `docker compose` on the three files of this run. */
export function compose(...words: string[]): string {
  return composeIn(root, [...files.flatMap((file) => ["-f", file]), ...words]);
}

/** A program in a running container. */
export const inside = (service: string, ...words: string[]) => compose("exec", "-T", service, ...words);
export const insideAs = (user: string, service: string, ...words: string[]) =>
  compose("exec", "-T", "--user", user, service, ...words);

let key = "";

/** A command of Hallkeep's, with a key of the owner's. */
export function hk(...words: string[]): string {
  return compose("exec", "-T", "-e", `HALLKEEP_KEY=${key}`, "hallkeep", "hallkeep", ...words);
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

/** Starts Hallkeep and the proxy, and sets Hallkeep up as its owner, Robin Vega, whose address is
 * then said to be theirs, since apps are told no other. */
export async function setUpHallkeep(browser: Browser): Promise<Person> {
  compose("up", "--detach", "--wait", "--quiet-pull", "hallkeep", "proxy");
  let said = "";
  await expect
    .poll(() => {
      said = compose("logs", "--no-log-prefix", "hallkeep");
      return said;
    })
    .toContain("/setup/");
  const owner = await device(browser, "robin@example.com");
  await setUpAt(linkIn(said), owner.page);
  key = JSON.parse(compose("exec", "-T", "hallkeep", "hallkeep", "key", "create", "--owner", "--json")).secret;
  hk("vouch", owner.email, "--yes");
  return owner;
}

/** Somebody else of the organization, with a passkey of their own, whom nothing is granted. */
export async function invite(browser: Browser, email: string, name: string): Promise<Person> {
  const person = await device(browser, email);
  await person.page.goto(linkIn(hk("person", "invite", email, "--by-hand")));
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

export const template = JSON.parse(readFileSync(`${root}/templates/apps/${app}.json`, "utf8"));
export const oidc = template.connections.find((one: { type: string }) => one.type === "oidc");

export interface Added {
  /** Each setting of the template, filled in, by the name of its field. */
  settings: Record<string, string>;
  /** Puts the values into any other text of the template. */
  filled: (text: string) => string;
}

/** Adds the app to Hallkeep with what "add" of the template says, gives the owner access, and fills the
 * template's settings in with what Hallkeep answers. */
export function addApp(person: Person): Added {
  const { add } = oidc;
  const own = (text: string) => text.replaceAll("{app_url}", appUrl);
  const words = ["app", "add", app, "--title", template.title, "--json"];
  for (const address of add.redirect_addresses) words.push("--redirect", own(address));
  for (const address of add.logout_addresses ?? []) words.push("--logout", own(address));
  if (add.public) words.push("--public");
  else if (!add.pkce_required) words.push("--no-pkce");
  if (add.groups_in_id_token) words.push("--groups-in-id-token");
  if (add.profile_in_id_token) words.push("--profile-in-id-token");
  if (add.offline_access) words.push("--offline-access");
  if (add.tell_sign_out_address) words.push("--tell-sign-out", own(add.tell_sign_out_address));
  const values: Record<string, string | null> = { ...JSON.parse(hk(...words)).settings, app_url: appUrl };
  hk("access", "grant", "--app", app, "--person", person.email);

  const filled = (text: string) =>
    text.replace(/\{([a-z][a-z0-9_]*)\}/g, (_, name: string) => {
      const value = values[name];
      if (value === null || value === undefined) throw new Error(`nothing is known for {${name}}`);
      return value;
    });
  const settings = Object.fromEntries(
    oidc.settings.map((one: { field: string; value: string }) => [
      one.field,
      one.value.includes("{client_secret}") && values.client_secret === null ? "" : filled(one.value),
    ]),
  );
  return { settings, filled };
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
