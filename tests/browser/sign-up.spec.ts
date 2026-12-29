// Signing up to an app, by somebody whom nobody invited: the pages at both widths, by keyboard alone, and what
// each says of what went wrong. That it leads on to the app in three browsers: journeys/onward.spec.ts.

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { App, everybodyFromElsewhere } from "./app.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

const SAM = "sam@example.com";

const heading = (page: Page) => page.getByRole("heading", { level: 1 });

/** Turned on as the owner does it, who is signed in here. */
async function letPeopleSignUp(hallkeep: Hallkeep, page: Page) {
  const signUp = `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/wiki/sign-up`;
  const on = await page.request.post(signUp, {
    headers: { origin: hallkeep.address },
    data: { owner: "robin@example.com" },
  });
  expect(on.ok(), await on.text()).toBe(true);
}

async function looksRight(page: Page, where: string) {
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      const { violations } = await new AxeBuilder({ page }).analyze();
      expect(violations, `${where} ${width} ${colorScheme}`).toEqual([]);
      const wider = "document.documentElement.scrollWidth - document.documentElement.clientWidth";
      expect(await page.evaluate(wider), `${where} ${width}`).toBe(0);
      const picture = `sign-up-${where}-${width}-${colorScheme}.png`;
      await page.screenshot({ path: test.info().outputPath(picture), fullPage: true });
    }
  }
}

test("somebody new signs up by keyboard alone, with what goes wrong read out", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.slow();
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  await page.context().clearCookies();

  await page.goto(app.address);
  await page.getByRole("link", { name: "Sign up" }).press("Enter");
  await expect(heading(page)).toHaveText("Sign up to Wiki");
  await looksRight(page, "address");
  await byKeyboard(page, "address");
  await page.getByLabel("Your email address").fill("sam");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByLabel("Your email address")).toHaveValue("sam");
  await expect(page.getByLabel("Your email address")).toBeFocused();
  await looksRight(page, "address-wrong");
  await page.getByLabel("Your email address").fill(SAM);
  await page.keyboard.press("Enter");

  await expect(heading(page)).toHaveText("Look at your email");
  await expect(page.getByText(SAM)).toBeVisible();
  await looksRight(page, "digits");
  const digits = await hallkeep.mailbox.digits(SAM);
  await page.getByLabel("The six digits").fill(digits === "000000" ? "000001" : "000000");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeVisible();
  await page.getByLabel("The six digits").fill(digits);
  await page.keyboard.press("Enter");

  await expect(heading(page)).toHaveText("What are you called?");
  await expect(page.getByLabel("Your name")).toBeFocused();
  await looksRight(page, "name");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByLabel("Your name")).toBeFocused();
  // Nor does the button for a passkey ask the device for one before there is a name.
  await page.getByRole("button", { name: "Sign up with a passkey" }).press("Enter");
  await expect(page.getByLabel("Your name")).toHaveAccessibleDescription("Fill this in.");
  await looksRight(page, "name-wrong");
  await page.getByLabel("Your name").focus();
  await page.keyboard.type("Sam Ito");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
});

test("whoever is invited as the owner reads that, and is it once they have signed up", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  // As if the owner had named somebody else.
  await hallkeep.database`UPDATE invitations SET address = ${SAM} WHERE address = 'robin@example.com'`;
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByRole("link", { name: "Sign up" }).click();
  await page.getByLabel("Your email address").fill(SAM);
  await page.keyboard.press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(SAM));
  await page.keyboard.press("Enter");
  await expect(page.getByText("You are invited to Customers of Wiki, as its owner.")).toBeVisible();
  await looksRight(page, "invited");
  await page.getByLabel("Your name").fill("Sam Ito");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
});

test("what somebody agrees to stands beside the button, and one that moved is read first", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  const look = `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/wiki/look`;
  const set = await page.request.patch(look, {
    headers: { origin: hallkeep.address },
    data: {
      terms_address: "https://example.com/terms",
      privacy_address: "https://example.com/privacy",
    },
  });
  expect(set.ok(), await set.text()).toBe(true);
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByRole("link", { name: "Sign up" }).click();
  await page.getByLabel("Your email address").fill(SAM);
  await page.keyboard.press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(SAM));
  await page.keyboard.press("Enter");

  const agrees = page.getByText(
    "By signing up you agree to the terms of Northwind Dental, linked on this page.",
  );
  await expect(agrees).toBeVisible();
  const terms = page.getByRole("link", { name: "Terms" });
  await expect(terms).toHaveAttribute("href", "https://example.com/terms");
  await looksRight(page, "agrees");

  await hallkeep.database`UPDATE looks SET terms_address = 'https://example.com/terms-of-2027'`;
  await page.getByLabel("Your name").fill("Sam Ito");
  await page.getByRole("button", { name: "Sign up with a passkey" }).click();
  await expect(page.getByRole("alert")).toContainText("moved while this page was open");
  await page.getByRole("button", { name: "Sign up to Wiki" }).click();
  await expect(page.getByRole("alert")).toContainText("You have not signed up yet.");
  await expect(terms).toHaveAttribute("href", "https://example.com/terms-of-2027");
  await looksRight(page, "terms-moved");
  await page.getByRole("button", { name: "Sign up with a passkey" }).click();
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
  const [kept] = await hallkeep.database`SELECT terms_address, privacy_address FROM agreements`;
  expect(kept).toEqual({
    terms_address: "https://example.com/terms-of-2027",
    privacy_address: "https://example.com/privacy",
  });
});

test("somebody new makes a passkey at the last step, and signs in with it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByRole("link", { name: "Sign up" }).click();
  await page.getByLabel("Your email address").fill(SAM);
  await page.keyboard.press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(SAM));
  await page.keyboard.press("Enter");
  await page.getByLabel("Your name").fill("Sam Ito");
  await page.getByRole("button", { name: "Sign up with a passkey" }).press("Enter");
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
  const made = await hallkeep.database`SELECT count(*)::int AS made FROM passkeys k
    JOIN people p ON p.id = k.person_id WHERE p.name = 'Sam Ito'`;
  expect(made[0]?.made).toBe(1);
});

test("somebody signed in signs up as who they are, from the page that turned them away", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.slow();
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  // One who belongs to where the app is from has no such way.
  await hallkeep.database`DELETE FROM access`;
  await page.goto(app.address);
  await expect(page.getByText("Whoever belongs or belonged there needs the word")).toBeVisible();
  await looksRight(page, "by-its-owner");
  await expect(page.getByRole("link", { name: "Sign up to Wiki" })).toHaveCount(0);
  await everybodyFromElsewhere(hallkeep);
  await hallkeep.database`UPDATE person_emails SET verified_at = NULL`;

  await page.goto(app.address);
  await expect(heading(page)).toHaveText("You do not have access to Wiki");
  await looksRight(page, "turned-away");
  await page.getByRole("link", { name: "Sign up to Wiki" }).press("Enter");
  await expect(heading(page)).toHaveText("First show that an address is yours");
  await looksRight(page, "none-shown");
  await hallkeep.database`UPDATE person_emails SET verified_at = now()`;
  await hallkeep.database`INSERT INTO person_emails (id, person_id, address, verified_at)
    SELECT gen_random_uuid(), id, 'vega@example.com', now() FROM people`;
  await page.reload();
  await expect(heading(page)).toHaveText("Which address is it?");
  await looksRight(page, "which-address");
  await page.getByRole("link", { name: "robin@example.com" }).press("Enter");
  await expect(heading(page)).toHaveText("Sign up to Wiki as Robin Vega?");
  await looksRight(page, "known");
  await page.getByText("I am not Robin Vega").press("Enter");
  await looksRight(page, "known-not-them");
  // The other address gets somebody in as them too, and they have not said that it is theirs.
  const signsUp = page.getByRole("button", { name: "Sign up as Robin Vega" });
  await signsUp.press("Enter");
  await expect(heading(page)).toHaveText("This stops working");
  await looksRight(page, "known-stops");
  await page.getByRole("button", { name: "Back" }).press("Enter");
  const other = page.getByRole("checkbox", { name: "vega@example.com" });
  await expect(other).not.toBeChecked();
  await other.press("Space");
  await signsUp.press("Enter");
  await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
  const [left] = await hallkeep.database`SELECT count(verified_at)::int AS shown FROM person_emails`;
  expect(left?.shown).toBe(2);

  // Their access is taken, and later their place.
  await hallkeep.database`DELETE FROM access`;
  await page.goto(app.address);
  await expect(page.getByText("You belong to Customers of Wiki")).toBeVisible();
  await looksRight(page, "belongs-there");
  await page.getByRole("button", { name: "Ask for access" }).press("Enter");
  await expect(page.getByText("The answer will be here")).toBeVisible();
  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    UPDATE memberships SET ended_at = now() WHERE organization_id =
      (SELECT id FROM organizations WHERE title = 'Customers of Wiki');
    SET session_replication_role = origin`);
  await page.goto(app.address);
  await expect(page.getByText("An admin of Customers of Wiki can invite you")).toBeVisible();
  await looksRight(page, "was-there");
});

test("whoever came in by an outside login alone is led to a way of their own", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  await letPeopleSignUp(hallkeep, page);
  await everybodyFromElsewhere(hallkeep);
  await hallkeep.database.unsafe(`INSERT INTO outside_logins (id, organization_id, kind, title)
      VALUES (md5('bakery')::uuid, md5('bakery')::uuid, 'google', 'Google');
    SET session_replication_role = replica;
    DELETE FROM session_proofs;
    INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
        outside_login_id, outside_edition)
      SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', md5('bakery')::uuid, now(),
        e.login_id, e.edition FROM sessions s, outside_editions e;
    SET session_replication_role = origin`);
  await page.goto(app.address);
  await expect(page.getByText("You came in by the login of an organization alone.")).toBeVisible();
  await looksRight(page, "by-an-outside-login");
  await page.getByRole("link", { name: "Sign in in a way of your own" }).press("Enter");
  await expect(heading(page)).toHaveText("Sign in to open Wiki");
  await page.getByRole("button", { name: "Use your passkey" }).press("Enter");
  await expect(heading(page)).toHaveText("First show that an address is yours");
});
