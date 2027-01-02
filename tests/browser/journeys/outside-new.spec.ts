// Somebody new by an outside login (ticket 44, part 3): with an invitation, and where everybody who comes by it is let
// in. The program asks another server by https alone, and trusts none that a test could be. So the browser is stopped
// before it, and who came back is put where the program keeps them. That way back is walked in
// crates/hallkeep/src/outside_coming.rs, and what is refused on these pages in outside_new.rs beside it.

import type { Page } from "@playwright/test";
import { ask, held } from "../console.ts";
import { expect, type Hallkeep, setUp, test } from "../hallkeep.ts";

type Login = { id: string };

const THERE = "https://login.northwind.example";
const press = (page: Page, name: string) => page.getByRole("button", { name }).press("Enter");
const follow = (page: Page, name: string) => page.getByRole("link", { name }).press("Enter");
const heading = (page: Page) => page.getByRole("heading", { level: 1 });

/** Every page of it at a phone's width and a desk's, light and dark. */
async function look(page: Page, name: string) {
  for (const colorScheme of ["dark", "light"] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await held(page, name, `${width}-${colorScheme}`, true);
    }
  }
}

/** Two logins that are on: GitHub, whose addresses are known beforehand, and one that lets in everybody. */
async function logins(hallkeep: Hallkeep, page: Page) {
  const add = (more: object) =>
    ask<Login>(page, hallkeep, "POST", "/outside-logins", {
      client_id: "hallkeep",
      client_secret: "a-secret-of-theirs",
      ...more,
    });
  const github = await add({ kind: "github" });
  const own = await add({
    kind: "open_id",
    title: "Northwind",
    issuer: THERE,
    lets_in: "everybody",
  });
  const rules = JSON.stringify({ methods: ["passkey", "outside_login"], second_step: false });
  await hallkeep.database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
  // Only SQL turns one on yet.
  await hallkeep.database`UPDATE outside_logins SET disabled_at = NULL`;
  return { github, own };
}

/**
 * Whoever says yes at GitHub is back with this account at `login`. Playwright holds no request that a redirect leads
 * to, and this one would leave the machine: so a page of the test's own goes on in the place of our 303.
 */
async function comesBack(
  hallkeep: Hallkeep,
  page: Page,
  login: Login,
  address: string,
  more: object = {},
) {
  await page.route(/\/(outside\/go|invitation\/[^/]+\/by)\//, async (route) => {
    const answer = await route.fetch({ maxRedirects: 0 });
    expect(answer.status()).toBe(303);
    const { location, ...headers } = answer.headers();
    const body = `<meta http-equiv="refresh" content="0;url=${location?.replaceAll("&", "&amp;")}">`;
    await route.fulfill({
      status: 200,
      headers: { ...headers, "content-type": "text/html" },
      body,
    });
  });
  await page.route("https://github.com/**", async (route) => {
    const id = await hallkeep.cameBack(login.id, {
      issuer: THERE,
      subject: address,
      address,
      called: address,
      name: "Kim Lind",
      name_there: "Kim Lind",
      ...more,
    });
    const body = `<a href="${hallkeep.address}/outside/account/${id}">Yes</a>`;
    await route.fulfill({ contentType: "text/html", body });
  });
}

/** Where they are, and what the log says of how they came. */
async function belongs(hallkeep: Hallkeep, address: string) {
  const said = await hallkeep.database`
    SELECT m.name::text, m.is_stranger, array_agg(l.kind::text ORDER BY l.id) AS kinds
    FROM memberships m JOIN audit_log l ON l.actor_id = m.id
    WHERE m.address = ${address} AND l.kind LIKE '%outside_login%' GROUP BY m.id`;
  return said.map((one) => ({ ...one }));
}

test("an invitation is taken by an outside login, whose host stands on the button", async ({
  hallkeep,
  page,
  browser,
}) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  const { github } = await logins(hallkeep, page);
  hallkeep.manage();
  hallkeep.run("person", "invite", "kim@example.com");
  const link = await hallkeep.mailbox.invitation("kim@example.com");

  const context = await browser.newContext();
  const kims = await context.newPage();
  await comesBack(hallkeep, kims, github, "kim@elsewhere.example");
  await kims.goto(link);
  await expect(kims.getByRole("link", { name: "Join with Northwind" })).toContainText(
    "At login.northwind.example, the login of Northwind Dental",
  );
  await look(kims, "invitation-outside");
  await follow(kims, "Join with GitHub");
  await follow(kims, "Yes");
  await expect(heading(kims)).toHaveText("Join Northwind Dental");
  await expect(kims.getByText("kim@example.com")).toBeVisible();
  await expect(kims.getByText("can read that you connected it")).toBeVisible();
  await look(kims, "outside-join-invited");
  await expect(kims.getByLabel("Your name")).toHaveValue("Kim Lind");
  await press(kims, "Join");
  await expect(kims).toHaveURL(`${hallkeep.address}/apps`);
  expect(await belongs(hallkeep, "kim@example.com")).toEqual([
    { name: "Kim Lind", is_stranger: false, kinds: ["outside_login_connected"] },
  ]);
  await context.close();

  // Ended and invited again, they come back by it as who they were.
  const places = () => hallkeep.database`SELECT id, person_id, ended_at FROM memberships
    WHERE address = 'kim@example.com'`;
  const was = await places();
  hallkeep.run("person", "end", "kim@example.com", "--yes");
  hallkeep.run("person", "invite", "kim@example.com");
  const again = await hallkeep.mailbox.invitation("kim@example.com", 2);
  const later = await browser.newContext();
  const back = await later.newPage();
  await comesBack(hallkeep, back, github, "kim@elsewhere.example");
  await back.goto(again);
  await expect(back.getByText("If that was you, sign in as you did then.")).toBeVisible();
  await look(back, "invitation-back");
  await follow(back, "Join with GitHub");
  await follow(back, "Yes");
  await expect(back.getByText("come back as who you were")).toBeVisible();
  await expect(back.getByLabel("Your name")).toHaveCount(0);
  await look(back, "outside-join-back");
  await press(back, "Join");
  await expect(back).toHaveURL(`${hallkeep.address}/apps`);
  expect(await places()).toEqual(was);
  await later.close();

  // Where somebody is signed in already, they are asked before Kim takes their place.
  const until = new Date(Date.now() + 600_000).toISOString();
  const instead = { instead: { signed_in_at: null, until } };
  await comesBack(hallkeep, page, github, "kim@elsewhere.example", instead);
  for (const answer of ["Stay signed in as", "Go on, and sign"]) {
    await page.goto(`${hallkeep.address}/outside/go/${github.id}`);
    await follow(page, "Yes");
    await expect(heading(page)).toContainText("Go on with another account?");
    await expect(page.getByText("kim@elsewhere.example")).toBeVisible();
    if (answer.startsWith("Stay")) await look(page, "outside-instead");
    await press(page, answer);
    await expect(page).not.toHaveURL(/outside/);
    await page.goto(`${hallkeep.address}/ways-in`);
    const kim = page.getByText("Kim Lind");
    if (answer.startsWith("Stay")) await expect(kim).toHaveCount(0);
    else await expect(kim.first()).toBeVisible();
  }
});

test("whoever comes uninvited shows an address by six digits, and joins", async ({
  hallkeep,
  page,
  browser,
}) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  const { own } = await logins(hallkeep, page);

  const context = await browser.newContext();
  const kims = await context.newPage();
  await comesBack(hallkeep, kims, own, "kim@elsewhere.example");
  await kims.goto(`${hallkeep.address}/sign-in`);
  await follow(kims, "Go on with GitHub");
  await follow(kims, "Yes");
  await expect(heading(kims)).toHaveText(
    "Northwind Dental does not know this Northwind account yet",
  );
  await look(kims, "outside-unknown");
  await follow(kims, "I am new here");
  // What the other server says is only filled in.
  await expect(kims.getByLabel("Your email address")).toHaveValue("kim@elsewhere.example");
  await look(kims, "outside-new");
  await kims.getByLabel("Your email address").fill("kim@example.com");
  await press(kims, "Send me a code");
  await expect(heading(kims)).toHaveText("Look at your email");
  await look(kims, "outside-digits");
  await kims.getByLabel("The six digits").fill(await hallkeep.mailbox.digits("kim@example.com"));
  await press(kims, "Go on");
  await expect(heading(kims)).toHaveText("Join Northwind Dental");
  await look(kims, "outside-join");
  expect(await belongs(hallkeep, "kim@example.com")).toEqual([]);
  await press(kims, "Join");
  await expect(kims).toHaveURL(`${hallkeep.address}/apps`);
  await look(kims, "outside-joined");
  expect(await belongs(hallkeep, "kim@example.com")).toEqual([
    {
      name: "Kim Lind",
      is_stranger: true,
      kinds: ["joined_by_outside_login", "outside_login_connected"],
    },
  ]);
  await context.close();
});
