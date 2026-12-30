// An app goes from authentik to Hallkeep and back, by docs/moving/README.md, and two people find what is theirs in it
// each time. scripts/try-app --move runs it, with what is said of the app beside this.

import { readFileSync } from "node:fs";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { app, appUrl, browserSettings, compose, hallkeep, hk, hkWith, type Person, passkey, root, setUpHallkeep, startHallkeep } from "../common.ts";
import { addApp, addPeople, authentik, digitsOf, type Somebody, signsInThere, starts, token } from "./authentik.ts";
import { standsAtHand } from "./at-hand.ts";
import type { Connection, Moved } from "./moved.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

/** With --stop: two people are in by authentik, and somebody goes on by hand. */
const stops = process.env.STOPS === "1";

let moved: Moved;
let owner: Person;
let people: Somebody[];
let there: Connection;
let here: Connection;
let everybody: string[];

test.afterAll(async ({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  for (const one of people ?? []) {
    console.log(`${one.login} is at ${one.page.url()}: ${await one.page.locator("body").innerText().catch(() => "")}`);
  }
  console.log(compose("logs", "--tail", "15", "app", "hallkeep"));
});

async function somebody(browser: Browser, login: string, name: string, digits: string): Promise<Somebody> {
  const context = await browser.newContext(browserSettings);
  context.setDefaultTimeout(60_000);
  const page = await context.newPage();
  const password = `${login} has a blue bicycle by the river`;
  return { login, name, email: `${login}@example.com`, password, digits, context, page };
}

/** What a login server says of itself, by its issuer, with the app's id and secret there. */
async function connection(page: Page, issuer: string, id: string, secret: string): Promise<Connection> {
  const discovery_address = `${issuer.replace(/\/$/, "")}/.well-known/openid-configuration`;
  const said = await (await page.goto(discovery_address))!.json();
  expect(said.issuer).toBe(issuer);
  return {
    issuer,
    discovery_address,
    client_id: id,
    client_secret: secret,
    authorization_address: said.authorization_endpoint,
    token_address: said.token_endpoint,
    userinfo_address: said.userinfo_endpoint,
    keys_address: said.jwks_uri,
  };
}

/** Here with the password and the digits that they have there, and with the word that the address is theirs. */
async function signsInHere(who: Somebody) {
  const { page } = who;
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/sign-in`));
  await page.getByText("Another way", { exact: true }).click();
  await page.getByRole("link", { name: "Use your password" }).click();
  await page.getByLabel("Your email address").fill(who.email);
  await page.getByLabel("Your password").fill(who.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByLabel("The six digits").fill(await digitsOf(who));
  await page.getByRole("button", { name: "Go on" }).click();
}

/** Signs in to the app anew, with nothing left of a session before anywhere. */
async function comesIn(who: Somebody, signsIn: (who: Somebody) => Promise<void>) {
  await who.context.clearCookies();
  await moved.signIn(who.page, who.email);
  await signsIn(who);
}

/** Whoever is in the group that leads can do more in the app, and nobody else. */
async function whoLeads() {
  if (!moved.leads) return;
  const can = await Promise.all(people.map((who) => moved.leads!.does(who.page)));
  expect(can).toEqual([true, false]);
}

/** Where an app asks for their address, whoever came with a move says here first that it is theirs. */
async function saysTheAddressIsTheirs(page: Page) {
  const question = page.getByRole("heading", { name: "Is this address yours?" });
  await expect(async () => {
    if (new URL(page.url()).origin === appUrl) return;
    await question.waitFor({ timeout: 2_000 });
  }).toPass();
  if (new URL(page.url()).origin === appUrl) return;
  console.log(`asked at Hallkeep: ${await page.locator("body").innerText()}`);
  await page.locator("button.yes").click();
}

/** Where more than the settings has to be changed, that is not said of an app that never needed it. */
async function needs(what: "there" | "back", from: Connection, to: Connection, signsIn: (who: Somebody) => Promise<void>) {
  if (!moved.besides) return;
  const [kim] = people;
  await comesIn(kim!, signsIn);
  if (signsIn === signsInHere) await saysTheAddressIsTheirs(kim!.page);
  expect(await moved.isIn(kim!.page)).toContain(moved.besides.refuses);
  await moved.besides[what](from, to);
}

const passwordForADay = "a-long-one-for-a-day";
const secrets = {
  AUTHENTIK_TOKEN: token,
  AUTHENTIK_DATABASE_PASSWORD: passwordForADay,
  PGSSLROOTCERT: "/certs/ca.crt",
};
const command = (...words: string[]) => hkWith(secrets, "import", "authentik", ...words);
const database = "postgres://hallkeep_import@database.example.com:5432/authentik";
const bring = (...words: string[]) =>
  JSON.parse(command("people", authentik, "--authentik-database", database, "--json", ...words));

test("two people have something in the app, which goes by authentik", async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  moved = await (await import(`./${app}.ts`)).default(browser);
  people = [
    await somebody(browser, "kim", "Kim Lund", "3132333435363738393031323334353637383930"),
    await somebody(browser, "lee", "Lee Hart", "3938373635343332313039383736353433323130"),
  ];
  await starts();
  await addPeople(people, moved.leads?.group);
  const made = await addApp(app, { by: moved.known, back: moved.back, verified: moved.verified === true, isPublic: moved.isPublic === true });
  const page = await (await browser.newContext(browserSettings)).newPage();
  there = await connection(page, `${authentik}/application/o/${app}/`, made.client_id, made.client_secret);
  if (moved.leads) there.leads = moved.leads.group;
  await moved.connect(there);
  for (const who of people) {
    await comesIn(who, signsInThere);
    expect(await moved.isIn(who.page)).toBe("");
  }
  expect(await moved.finds(people[0]!.page)).toBe(false);
  await moved.leaves(people[0]!.page);
  expect(await moved.finds(people[0]!.page)).toBe(true);
  await whoLeads();
  everybody = await moved.everybody();
  console.log(`by authentik the app has ${JSON.stringify(everybody)}`);
});

test("and it stays there, for somebody who goes on by hand", async () => {
  test.skip(!stops);
  standsAtHand(await startHallkeep(), people, moved.atHand);
});

test("they come to Hallkeep by the guide, with their ids", async ({ browser }) => {
  test.skip(stops);
  test.setTimeout(15 * 60_000);
  owner = await setUpHallkeep(browser);
  owner.context.setDefaultTimeout(60_000);
  const login = ["psql", "--username=authentik", "--quiet", "--set=ON_ERROR_STOP=1"];
  const makes = readFileSync(`${root}/docs/moving/login-2026.11.sql`, "utf8");
  compose("exec", "-T", "authentik-postgres", ...login, "-c", makes);
  compose("exec", "-T", "authentik-postgres", ...login, "-c", `ALTER ROLE hallkeep_import PASSWORD '${passwordForADay}'`);

  const asked = bring();
  await owner.page.goto(asked.link);
  const again = owner.page.getByRole("link", { name: /Sign in/ });
  if ((await again.count()) > 0) {
    await again.first().click();
    await passkey(owner.page);
  }
  await owner.page.getByRole("button", { name: /^Yes, copy/ }).click();
  await expect(owner.page.getByRole("button", { name: /^Yes, copy/ })).toHaveCount(0);

  const move = ["--move", asked.move];
  const brought = bring(...move, "--into", "/tmp/from-authentik");
  console.log(`brought: ${JSON.stringify(brought)}`);
  for (const file of ["groups.toml", `app-${app}.toml`]) {
    const plan = JSON.parse(hk("plan", `/tmp/from-authentik/${file}`, "--json"));
    hk("apply", plan.id);
  }
  // Until the ids are kept the app would take everybody for somebody new.
  if (!moved.isPublic) expect(() => hk("app", "new-secret", app)).toThrow("ids_not_kept");
  const kept = bring(...move);
  console.log(`the ids: ${JSON.stringify(kept.apps)}`);
  // An app that needs more than its settings gets no plain yes. It is told what, to note it.
  const noted = [...(moved.leads ? ["groups"] : []), ...(moved.besides ? ["accounts"] : [])];
  if (noted.length > 0) expect(() => command("check", authentik, app)).toThrow("with the three settings alone");
  // It ends with 0 only when the app can be switched.
  const checked = command("check", authentik, app, ...noted.flatMap((what) => ["--noted", what]));
  console.log(checked);
  expect(checked).toContain("it can be switched");
});

test("moved to Hallkeep, the app knows them again", async () => {
  test.skip(stops);
  test.setTimeout(20 * 60_000);
  // One that has no secret gets none.
  const made = JSON.parse(hk("app", moved.isPublic ? "show" : "new-secret", app, "--json"));
  here = await connection(owner.page, hallkeep, made.settings.client_id, made.settings.client_secret);
  if (moved.leads) {
    // Its name there is its title here, and an app is told the short one.
    const { items } = JSON.parse(hk("group", "list", "--json"));
    here.leads = items.find((one: { title: string }) => one.title === moved.leads!.group).name;
  }
  if (moved.withoutPkce) hk("app", "change", app, "--pkce", "false");
  await moved.connect(here);
  await needs("there", there, here, signsInHere);
  for (const who of people) {
    await comesIn(who, signsInHere);
    await saysTheAddressIsTheirs(who.page);
    expect(await moved.isIn(who.page)).toBe("");
  }
  expect(await moved.finds(people[0]!.page)).toBe(true);
  expect(await moved.finds(people[1]!.page)).toBe(false);
  await whoLeads();
  expect(await moved.everybody()).toEqual(everybody);
});

test("and back with the three old values, it does so too", async () => {
  test.skip(stops);
  test.setTimeout(20 * 60_000);
  await moved.connect(there);
  await needs("back", here, there, signsInThere);
  for (const who of people) {
    await comesIn(who, signsInThere);
    expect(await moved.isIn(who.page)).toBe("");
  }
  expect(await moved.finds(people[0]!.page)).toBe(true);
  expect(await moved.finds(people[1]!.page)).toBe(false);
  await whoLeads();
  expect(await moved.everybody()).toEqual(everybody);
});
