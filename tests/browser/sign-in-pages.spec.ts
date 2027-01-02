// What the sign-in pages say of themselves: whose a link is, what is wrong with a field, which ways somebody has. And
// what a browser that several people share still knows of whoever was there before.

import type { Page } from "@playwright/test";
import { ask } from "./console.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";

const heading = (page: Page) => page.getByRole("heading", { level: 1 });
const press = (page: Page, name: string) => page.getByRole("button", { name }).click();

/** With LOOK it leaves a picture of the page, on a phone and on a desk. */
async function looks(page: Page, name: string) {
  for (const width of [360, 1280]) {
    await page.setViewportSize({ width, height: width === 360 ? 740 : 800 });
    const wide = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(wide, `${name} at ${width}`).toBeLessThanOrEqual(width);
    if (process.env.LOOK) await page.screenshot({ path: `shots/${name}-${width}.png`, fullPage: true });
  }
}

/** Shows that the address is theirs, sets a password, and lets everybody sign in by one. */
async function withPassword(hallkeep: Hallkeep, page: Page) {
  await page.goto(`${hallkeep.address}/ways-in`);
  await press(page, "Send a code to it");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(ROBIN));
  await press(page, "This address is mine");
  await page.goto(`${hallkeep.address}/ways-in/password`);
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press(page, "Set it");
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey", "password", "email_code"], "second_step": false}'`;
}

async function signOut(hallkeep: Hallkeep, page: Page) {
  await page.goto(`${hallkeep.address}/apps`);
  await press(page, "Sign out");
  await expect(heading(page)).toHaveText("Sign in");
}

async function typePassword(hallkeep: Hallkeep, page: Page, password: string) {
  await page.goto(`${hallkeep.address}/sign-in/password`);
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill(password);
  await press(page, "Sign in");
}

/** An outside login of their organization, by which whoever is signed in came just now. */
async function cameByOutsideLogin({ database: db }: Hallkeep, title: string) {
  await db`INSERT INTO outside_logins (id, organization_id, kind, title, disabled_at)
    SELECT id, id, 'google', ${title}, NULL FROM organizations`;
  await db`INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
    SELECT gen_random_uuid(), m.organization_id, m.person_id, l.id, 'https://accounts.google.com', 'one', now()
    FROM memberships m, outside_logins l`;
}

test("the next person at a browser is not told who signed in there before", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await withPassword(hallkeep, page);
  const kept = async () => {
    const cookies = await page.context().cookies();
    return cookies.filter((cookie) => cookie.name.endsWith("hk_typed")).length;
  };
  const filledIn = async () => {
    await page.goto(`${hallkeep.address}/recover?after=password`);
    return page.getByLabel("Your email address").inputValue();
  };

  // It goes along with whoever gives up on their password, until they are in.
  await signOut(hallkeep, page);
  await typePassword(hallkeep, page, "not my password");
  await expect(page.getByRole("alert")).toContainText("do not go together");
  expect(await filledIn()).toBe(ROBIN);
  await typePassword(hallkeep, page, PASSWORD);
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  expect(await kept()).toBe(0);
  expect(await filledIn()).toBe("");

  // And what was typed while they were signed in goes as they leave.
  await typePassword(hallkeep, page, "not my password");
  expect(await kept()).toBe(1);
  await signOut(hallkeep, page);
  expect(await kept()).toBe(0);
  expect(await filledIn()).toBe("");
});

test("what is wrong with a field is read out, and the cursor is in it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await withPassword(hallkeep, page);
  const isSaid = async (label: string, says: RegExp) => {
    await expect(page.getByRole("alert")).toHaveText(says);
    const field = page.getByLabel(label);
    await expect(field).toHaveAccessibleDescription(says);
    await expect(field).toBeFocused();
  };
  await page.goto(`${hallkeep.address}/ways-in/password`);
  await page.getByLabel("Your new password").fill("password1234");
  await press(page, "Change it");
  await isSaid("Your new password", /Many people use this one/);

  hallkeep.manage();
  hallkeep.run("person", "invite", "sam@example.com");
  const invitation = await hallkeep.mailbox.invitation("sam@example.com");
  await signOut(hallkeep, page);
  for (const [path, button] of [
    ["/sign-in/code", "Send me a code"],
    ["/recover", "Send me a link"],
  ] as const) {
    await page.goto(`${hallkeep.address}${path}`);
    // A browser takes this for an address, and it is too long for one.
    await page.getByLabel("Your email address").fill(`robin@${"a.".repeat(130)}example.com`);
    await press(page, button);
    await isSaid("Your email address", /at most 254 characters/);
  }

  await page.goto(`${invitation}/password`);
  await page.getByLabel("Your name").fill("Sam Whitlock");
  await page.getByLabel("First name").fill("x".repeat(300));
  await page.getByLabel("Your new password").fill("nine quiet yellow trains");
  await press(page, "Join and sign in");
  await isSaid("First name", /200/);
});

test("the links of an organization say whose they are, and come after the way in", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await ask(page, hallkeep, "PATCH", "/look", {
    line: "Welcome back.",
    help_address: "https://example.com/help",
    terms_address: "https://example.com/terms",
    privacy_address: "https://example.com/privacy",
  });
  await signOut(hallkeep, page);
  await page.goto(`${hallkeep.address}/sign-in`);
  for (const name of ["Help from", "Terms of", "Privacy at"]) {
    await expect(
      page.getByRole("link", { name: `${name} Northwind Dental`, exact: true }),
    ).toBeVisible();
  }
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Use your passkey" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Help from" })).toBeFocused();
  await looks(page, "links-after");
});

test("how they sign in tells a passkey from an account elsewhere, and names a login that does not count", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await cameByOutsideLogin(hallkeep, "Northwind Google");
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(heading(page)).toHaveText("You have two ways to sign in");
  await expect(page.getByText("Add a second passkey, so that you still get in")).toBeVisible();

  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    DELETE FROM session_proofs;
    INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
        outside_login_id, outside_edition)
      SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', e.organization_id, now(),
        e.login_id, e.edition FROM sessions s, outside_editions e;
    SET session_replication_role = origin`);
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(heading(page)).toHaveText("Sign in");
  await expect(
    page.getByText(
      "You are signed in as Robin Vega by Northwind Google. That login does not count for this: sign in by something of your own.",
    ),
  ).toBeVisible();
  await expect(page.getByRole("link", { name: "See how you get a passkey" })).toBeVisible();
  await looks(page, "by-northwind-google");
});
