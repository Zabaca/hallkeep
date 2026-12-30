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
  await expect(page.getByText("Ask an admin there to start a recovery for you, and if you belong to several, an admin of each.")).toBeVisible();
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

test("times are the reader's own before they are drawn, and UTC without script", async ({
  hallkeep,
  device: _,
  page,
  context,
  browser,
}) => {
  await setUp(hallkeep, page);
  // Where it is another day than in Greenwich for most of the day.
  const timezoneId = "Pacific/Kiritimati";
  const storageState = await context.storageState();
  const there = await browser.newContext({ timezoneId, storageState });
  const own = await there.newPage();
  // What stands in the page each time that it is about to be drawn, and how far anything moved.
  await own.addInitScript(() => {
    const seen = { drawn: [] as string[], moved: 0 };
    Object.assign(window, { seen });
    const look = () => {
      for (const time of document.querySelectorAll("time")) seen.drawn.push(time.textContent);
      requestAnimationFrame(look);
    };
    look();
    new PerformanceObserver((list) => {
      for (const one of list.getEntries()) seen.moved += (one as unknown as { value: number }).value;
    }).observe({ type: "layout-shift", buffered: true });
  });
  // The type moves a line by a pixel when it comes, with times or without.
  await own.route("**/fonts/*", (route) => route.abort());
  await own.route("**/scripts/times.js", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 300));
    await route.continue();
  });
  await own.goto(`${hallkeep.address}/ways-in`);
  const since = own.getByText(/^Signed in with a passkey on /).locator("time");
  const at = new Date((await since.getAttribute("datetime")) ?? "");
  const say = (form: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat("en-GB", { timeZone: timezoneId, ...form }).format(at);
  const day = say({ day: "numeric", month: "long", year: "numeric" });
  const time = say({ hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
  await expect(since).toHaveText(`${day} at ${time}`);
  await own.evaluate(() => new Promise((next) => requestAnimationFrame(next)));
  const seen = await own.evaluate(
    () => (window as unknown as { seen: { drawn: string[]; moved: number } }).seen,
  );
  expect(seen.drawn).toContain(`${day} at ${time}`);
  expect(seen.drawn.filter((text) => text.includes("UTC"))).toEqual([]);
  expect(seen.moved).toBe(0);
  await there.close();

  const off = await browser.newContext({ timezoneId, storageState, javaScriptEnabled: false });
  const plain = await off.newPage();
  await plain.goto(`${hallkeep.address}/ways-in`);
  await expect(plain.getByText(/^Signed in with a passkey on /)).toHaveText(/ at \d\d:\d\d UTC\.$/);
  await off.close();
});

test("a second step is set up on the phone that has the app", async ({
  hallkeep,
  device: _,
  page,
  context,
  browser,
}) => {
  await setUp(hallkeep, page);
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey", "password"], "second_step": false}'`;
  const open = `${hallkeep.address}/ways-in/second-step`;
  await page.goto(open);
  await expect(page.getByRole("link", { name: "Open the app" })).toBeHidden();

  const phone = await browser.newContext({
    storageState: await context.storageState(),
    viewport: { width: 360, height: 780 },
    hasTouch: true,
    isMobile: true,
    permissions: ["clipboard-read", "clipboard-write"],
  });
  const own = await phone.newPage();
  await own.goto(open);
  const link = own.getByRole("link", { name: "Open the app" });
  await expect(link).toBeVisible();
  await own.getByText("I cannot use the picture").click();
  const key = (await own.locator("code.secret").innerText()).replaceAll(" ", "");
  const address = new URL((await link.getAttribute("href")) ?? "");
  expect([address.protocol, address.searchParams.get("secret")]).toEqual(["otpauth:", key]);
  await own.getByRole("button", { name: "Copy the key" }).click();
  await expect(own.getByRole("status")).toHaveText("It is copied.");
  expect(await own.evaluate(() => navigator.clipboard.readText())).toBe(key);
  const { violations } = await new AxeBuilder({ page: own }).analyze();
  expect(violations).toEqual([]);
  const wide = await own.evaluate(() => document.documentElement.scrollWidth);
  expect(wide).toBeLessThanOrEqual(360);
  if (process.env.LOOK) await own.screenshot({ path: `${process.env.LOOK}/phone.png`, fullPage: true });
  await own.getByRole("link", { name: "add a passkey instead" }).click();
  await expect(heading(own)).toHaveText("Add a passkey");
  await phone.close();
});
