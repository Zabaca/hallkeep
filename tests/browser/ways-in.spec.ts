// Passwords, codes by email, second steps and getting back in, as a person goes through them, with the
// wrong turns they take.

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";

const heading = (page: Page) => page.getByRole("heading", { level: 1 });
const press = (page: Page, name: string) => page.getByRole("button", { name }).click();

/** Shows by a code that the address is theirs, from the page of how they sign in. */
async function showAddress(hallkeep: Hallkeep, page: Page) {
  await page.goto(`${hallkeep.address}/ways-in`);
  await press(page, "Send a code to it");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(ROBIN));
  await press(page, "This address is mine");
  await expect(page.getByRole("status")).toContainText("address");
}

async function setPassword(page: Page) {
  await page.getByRole("link", { name: "Set a password" }).click();
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press(page, "Set it");
  await expect(page.getByRole("status")).toBeVisible();
}

/** Gives the key of the app, and the codes. */
async function setSecondStep(page: Page): Promise<[string, string[]]> {
  await page.getByRole("link", { name: "Set up a second step" }).click();
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await page.getByLabel("The six digits it shows now").fill("000000");
  await press(page, "Turn it on");
  // The key stays the same, so nobody has to begin again on their phone.
  await expect(page.getByRole("alert")).toBeVisible();
  expect(await page.locator("code.secret").textContent()).toBe(key);
  await page.getByLabel("The six digits it shows now").fill(digitsOf(key));
  await press(page, "Turn it on");
  await expect(heading(page)).toHaveText("Write these codes down");
  const codes = await page.locator(".codes code").allInnerTexts();
  expect(codes).toHaveLength(10);
  // Loading the page again makes no others: these are the ones that were written down.
  await page.reload();
  await expect(heading(page)).toHaveText("Your recovery codes were shown");
  await page.getByRole("link", { name: "I have written them down" }).click();
  return [key, codes];
}

async function signOut(hallkeep: Hallkeep, page: Page) {
  await page.goto(`${hallkeep.address}/apps`);
  await press(page, "Sign out");
}

async function another(page: Page, way: string) {
  await page.getByText("Another way", { exact: true }).click();
  await page.getByRole("link", { name: way }).click();
}

async function typePassword(page: Page, password: string) {
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill(password);
  await press(page, "Sign in");
}

test("whoever signed in by a password that is not enough is asked for the passkey, and gets in with it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await showAddress(hallkeep, page);
  await setPassword(page);
  await signOut(hallkeep, page);
  await another(page, "Use your password");
  await typePassword(page, PASSWORD);

  await expect(heading(page)).toHaveText("Sign in");
  await expect(page.getByText("your password is not enough here")).toBeVisible();
  await expect(page.getByRole("link", { name: "I cannot get in" })).toBeVisible();
  await page.getByText("Another way", { exact: true }).click();
  await expect(page.getByRole("link", { name: "Use your password" })).toHaveCount(0);
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 800 });
    const wide = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(wide).toBeLessThanOrEqual(width);
    if (process.env.LOOK) await page.screenshot({ path: `shots/not-enough-${width}.png`, fullPage: true });
  }
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  await press(page, "Use your passkey");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("a password and a second step, set up and used, with the wrong ones", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(page.getByText("first show below that your address is yours")).toBeVisible();
  await showAddress(hallkeep, page);

  // One that everybody tries first is refused beside its field.
  await page.getByRole("link", { name: "Set a password" }).click();
  await page.getByLabel("Your new password").fill("password1234");
  await press(page, "Set it");
  await expect(page.getByLabel("Your new password")).toHaveAccessibleDescription(
    /Many people use this one/,
  );
  await page.getByRole("link", { name: "Back to how you sign in" }).click();
  await setPassword(page);
  const [key, codes] = await setSecondStep(page);

  await signOut(hallkeep, page);
  await another(page, "Use your password");
  await typePassword(page, "not my password");
  await expect(page.getByRole("alert")).toContainText("do not go together");
  await expect(page.getByLabel("Your email address")).toHaveValue(ROBIN);
  await expect(page.getByLabel("Your password")).toHaveValue("");
  await typePassword(page, PASSWORD);
  await expect(heading(page)).toHaveText("Now your second step");
  const digits = page.getByLabel("The six digits, or a recovery code");
  await expect(digits).toBeFocused();
  await page.keyboard.type("000000");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeVisible();
  await digits.fill(digitsOf(key, 1));
  await press(page, "Go on");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);

  await signOut(hallkeep, page);
  await another(page, "Use your password");
  await typePassword(page, PASSWORD);
  await page.getByText("I do not have my phone").click();
  await digits.fill(codes[0] ?? "");
  await press(page, "Go on");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(page.getByText("You have 9 recovery codes left.")).toBeVisible();
});

test("a code by email signs in, once and in its own browser", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  await showAddress(hallkeep, page);
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey", "email_code"], "second_step": false}'`;
  await signOut(hallkeep, page);
  await another(page, "Get a code by email");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press(page, "Send me a code");
  await expect(heading(page)).toHaveText("Look at your email");
  const digits = await hallkeep.mailbox.digits(ROBIN, 2);

  const elsewhere = await (await browser.newContext()).newPage();
  await elsewhere.goto(page.url());
  await elsewhere.getByLabel("The six digits").fill(digits);
  await press(elsewhere, "Sign in");
  await expect(elsewhere.getByRole("alert")).toBeVisible();

  await page.getByLabel("The six digits").fill(digits === "123456" ? "654321" : "123456");
  await press(page, "Sign in");
  await expect(page.getByRole("alert")).toBeVisible();
  // As someone copies them out of a letter.
  await page.getByLabel("The six digits").fill(` ${digits.slice(0, 3)} ${digits.slice(3)} `);
  await press(page, "Sign in");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("someone who lost everything gets back in by email and their second step", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  await showAddress(hallkeep, page);
  await setPassword(page);
  const [, codes] = await setSecondStep(page);
  await signOut(hallkeep, page);
  await device.forgetAll();

  await another(page, "I cannot get in");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press(page, "Send me a link");
  await expect(page.getByText("The link works once, for an hour.")).toBeVisible();
  const link = await hallkeep.mailbox.link(ROBIN);
  await page.goto(link);
  await expect(heading(page)).toHaveText("One more thing, Robin Vega");
  await page.getByLabel("The six digits, or a recovery code").fill(codes[1] ?? "");
  await press(page, "Go on");

  await expect(heading(page)).toHaveText("Make a new passkey, Robin Vega");
  // Nothing is chosen for them.
  await expect(page.getByRole("radio", { checked: true })).toHaveCount(0);
  await press(page, "Make your passkey");
  const remove = page.getByRole("radio", { name: /^Remove it/ });
  await expect(remove).toBeFocused();
  await expect(remove).toHaveAccessibleDescription("Choose one of the two.");
  await remove.check();
  await press(page, "Make your passkey");
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(page.getByText("Someone got back in as you")).toBeVisible();
  await expect(page.getByRole("link", { name: "Set a password" })).toBeVisible();
  await page.goto(link);
  await expect(page.getByText("Ask for a new one")).toBeVisible();
});

test("a link alone is not enough where two steps are asked for, and says what is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await showAddress(hallkeep, page);
  await signOut(hallkeep, page);
  await page.goto(`${hallkeep.address}/recover`);
  await page.getByLabel("Your email address").fill(ROBIN);
  await press(page, "Send me a link");
  await page.goto(await hallkeep.mailbox.link(ROBIN));
  await expect(page.getByText("Ask an admin there to start a recovery for you.")).toBeVisible();
  await expect(page.getByRole("button")).toHaveCount(0);
  // Robin is the only owner, so nobody there can.
  await page.getByText("Nobody there can do that").click();
  await expect(page.getByText("hallkeep recover-owner")).toBeVisible();
});

test("ways to sign in are named and removed, but never the last", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/ways-in`);
  await page.getByText("Rename or remove").click();
  await press(page, "Remove this passkey");
  await expect(page.getByText("Add another way first")).toBeVisible();
  await page.getByRole("link", { name: "Go to how I sign in" }).click();
  await device.forgetAll();
  await page.getByRole("link", { name: "Add a passkey" }).click();
  await page.getByLabel("What to call it").fill("Phone");
  await press(page, "Make a passkey");
  await expect(page.getByRole("status")).toBeVisible();
  await page.getByText("Rename or remove Phone").click();
  await page.getByLabel("A new name for Phone").fill("Work phone");
  await press(page, "Rename it");
  await expect(page.getByRole("strong").getByText("Work phone")).toBeVisible();
  await page.getByText("Rename or remove First passkey").click();
  await press(page, "Remove this passkey");
  await expect(page.getByRole("status")).toBeVisible();
  await expect(page.getByText("First passkey")).toHaveCount(0);
});

test("after a while, how one signs in is changed only by signing in once more", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '1 hour'`;
  await page.getByRole("link", { name: "How you sign in" }).click();
  await expect(page.getByText("show once more that it is you")).toBeVisible();
  await press(page, "Use your passkey");
  await expect(page).toHaveURL(`${hallkeep.address}/ways-in`);

  // The same when it grew old while the page was open.
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '1 hour'`;
  await page.getByText("Rename or remove").click();
  await press(page, "Rename it");
  await expect(heading(page)).toHaveText("Sign in again first");
  await page.getByRole("link", { name: "Go to how I sign in" }).click();
  await press(page, "Use your passkey");
  await expect(page).toHaveURL(`${hallkeep.address}/ways-in`);
});

test("another browser is seen, and signed out from here, on a phone too", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const db = hallkeep.database;
  await db`INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
    SELECT uuidv7(), person_id, decode(repeat('ab', 32), 'hex'), now() + interval '1 day'
    FROM memberships`;
  await db`INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
    SELECT gen_random_uuid(), id, person_id, 'password', created_at FROM sessions
    WHERE cookie_hash = decode(repeat('ab', 32), 'hex')`;
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto(`${hallkeep.address}/ways-in`);
  await expect(page.getByText("Another sign-in")).toBeVisible();
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over).toBe(0);
  await page.getByRole("button", { name: /^Sign out there/ }).click();
  await expect(page.getByRole("status")).toHaveText(
    "You are signed out of Hallkeep there. An app you opened there may keep you signed in until you sign out in it too.",
  );
  await expect(page.getByText("Another sign-in")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Sign out everywhere else" })).toHaveCount(0);
});
