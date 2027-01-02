import AxeBuilder from "@axe-core/playwright";
import type { Browser, Page } from "@playwright/test";
import { App } from "./app.ts";
import { Device, linkIn } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

/** Another person at a device of their own. */
async function somebody(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  return page;
}

/** An app that everybody in the group Staff may open. */
async function anApp(hallkeep: Hallkeep): Promise<App> {
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  hallkeep.run("group", "add", "staff");
  hallkeep.run("access", "grant", "--app", "wiki", "--group", "staff");
  return app;
}

test("a letter brings somebody in and to an app within two minutes", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  const app = await anApp(hallkeep);

  const began = Date.now();
  hallkeep.run("person", "invite", "sam@example.com", "--group", "staff");
  const link = await hallkeep.mailbox.invitation("sam@example.com");
  const sams = await somebody(browser);
  await sams.goto(link);
  await expect(sams.getByRole("heading", { level: 1 })).toHaveText("Join Northwind Dental");
  await expect(sams.getByText("sam@example.com")).toBeVisible();
  // With the keyboard alone.
  await sams.getByLabel("Your name").focus();
  await sams.keyboard.type("Sam Ito");
  await sams.keyboard.press("Enter");
  await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
  await sams.goto(app.address);
  await expect(sams.locator("body")).toContainText("Hello Sam Ito");
  const took = Date.now() - began;
  console.log(`from the command to signed in to the app: ${took} ms`);
  expect(took).toBeLessThan(120_000);

  await sams.goto(link);
  await expect(sams.getByRole("heading", { level: 1 })).toHaveText(
    "This invitation does not work any more",
  );
  app.stop();
});

test("someone of another organization joins as who they are, and opens an app", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  const app = await anApp(hallkeep);
  const made = hallkeep.run("organization", "create", "Southwind", "--owner", "kim@example.com");
  const kims = await somebody(browser);
  await kims.goto(linkIn(made));
  await kims.getByLabel("Your name").fill("Kim Lund");
  await kims.getByRole("button", { name: "Make your passkey" }).click();
  await expect(kims).toHaveURL(`${hallkeep.address}/console/southwind`);

  // Signed out, and the page says nothing of whether they are known.
  await kims.goto(`${hallkeep.address}/apps`);
  await kims.getByRole("button", { name: "Sign out" }).click();
  hallkeep.run("person", "invite", "kim@example.com", "--group", "staff");
  await kims.goto(await hallkeep.mailbox.invitation("kim@example.com"));
  await kims.getByText("I sign in here already").click();
  await kims.getByRole("button", { name: "Sign in to join" }).click();
  await kims.getByRole("button", { name: "Use your passkey" }).click();
  await expect(kims.getByRole("heading", { level: 1 })).toHaveText(
    "Join Northwind Dental as Kim Lund?",
  );
  await kims.getByRole("button", { name: "Join as Kim Lund" }).click();
  await expect(kims).toHaveURL(new RegExp(`^${hallkeep.address}/console`));
  await kims.goto(app.address);
  await expect(kims.locator("body")).toContainText("Hello Kim Lund");
  const [people] = await hallkeep.database`SELECT count(*)::int AS count FROM people`;
  expect(people?.count).toBe(2);
  app.stop();
});

test("somebody new joins with a password where no passkey counts", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  hallkeep.run("person", "invite", "sam@example.com");
  const rules = { methods: ["password"], second_step: false };
  await hallkeep.database`UPDATE organizations SET rules = ${hallkeep.database.json(rules)}`;
  const sams = await (await browser.newContext()).newPage();
  await sams.goto(await hallkeep.mailbox.invitation("sam@example.com"));
  await expect(sams.getByRole("button", { name: "Make your passkey" })).toHaveCount(0);
  await sams.getByRole("link", { name: "Set a password to join" }).click();
  await sams.getByLabel("Your name").fill("Sam Ito");
  await expect(sams.getByLabel("You sign in with")).toHaveValue("sam@example.com");
  await sams.getByLabel("Your new password").fill("sam@example.com");
  await sams.keyboard.press("Enter");
  // What they typed as their name is still there.
  await expect(sams.getByText("This is little more than your name")).toBeVisible();
  await expect(sams.getByLabel("Your name")).toHaveValue("Sam Ito");
  await sams.getByLabel("Your new password").fill("seven green boats");
  await sams.keyboard.press("Enter");
  await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
  await sams.getByRole("button", { name: "Sign out" }).click();
  await sams.goto(`${hallkeep.address}/sign-in/password`);
  await sams.getByLabel("Your email address").fill("sam@example.com");
  await sams.getByLabel("Your password").fill("seven green boats");
  await sams.keyboard.press("Enter");
  await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
});

/** Somebody who has another passkey, a password and an address, and is invited elsewhere. */
async function withMore(hallkeep: Hallkeep): Promise<string> {
  const db = hallkeep.database;
  hallkeep.run("vouch", "robin@example.com", "--yes");
  const made = hallkeep.run("organization", "create", "Southwind", "--owner", "work@example.com");
  await db`INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name, last_used_at)
    SELECT gen_random_uuid(), person_id, passkey_domain, 'another', '{}', 'Office laptop', now()
    FROM passkeys`;
  await db`INSERT INTO passwords (person_id, hash, changed_at)
    SELECT DISTINCT person_id, 'none', now() - interval '1 day' FROM passkeys`;
  await db`INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
    SELECT gen_random_uuid(), person_id, pg_catalog.sha256('elsewhere'::bytea), expires_at
    FROM sessions`;
  return linkIn(made);
}

test("whoever joins ticks what is theirs, and reads what stops working", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const db = hallkeep.database;
  await page.goto(await withMore(hallkeep));
  // The passkey that they have just made is not among them.
  await expect(page.getByRole("checkbox")).toHaveCount(3);
  const laptop = page.getByRole("checkbox", { name: /^Office laptop/ });
  const password = page.getByRole("checkbox", { name: /^The password/ });
  const address = page.getByRole("checkbox", { name: /^robin@example.com/ });
  for (const box of [laptop, password, address]) await expect(box).not.toBeChecked();
  await expect(page.getByText("On your other devices you sign in again.")).toBeVisible();
  await password.check();
  await page.getByRole("button", { name: "Join as Robin Vega" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("This stops working");
  await expect(page.getByRole("listitem")).toHaveCount(2);
  await expect(page).toHaveTitle("This stops working");
  // They forgot one, and go back.
  await page.getByRole("button", { name: "Back" }).click();
  await expect(password).toBeChecked();
  await expect(laptop).not.toBeChecked();
  await address.check();
  await page.getByRole("button", { name: "Join as Robin Vega" }).click();
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("listitem")).toContainText("Office laptop");
  await page.getByRole("button", { name: "Go on" }).click();
  await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/console`));
  const [left] = await db`SELECT (SELECT count(*)::int FROM passkeys) AS passkeys,
    (SELECT count(*)::int FROM passwords) AS passwords,
    (SELECT count(verified_at)::int FROM person_emails) AS addresses`;
  expect(left).toEqual({ passkeys: 1, passwords: 1, addresses: 1 });
});

test("whoever is left with nothing makes a passkey to join", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const db = hallkeep.database;
  const link = await withMore(hallkeep);
  await db`UPDATE organizations SET rules = ${db.json({ methods: ["passkey", "password"], second_step: false })}`;
  await db`DELETE FROM passkeys`;
  await page.goto(link);
  await page.getByRole("button", { name: "Join as Robin Vega" }).click();
  await expect(page.getByText("You need a passkey to get in from then on.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Go on" })).toHaveCount(0);
  await page.getByRole("button", { name: "Make a passkey and join" }).click();
  await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/console`));
  const [left] = await db`SELECT (SELECT count(*)::int FROM passkeys) AS passkeys,
    (SELECT count(*)::int FROM passwords) AS passwords,
    (SELECT count(verified_at)::int FROM person_emails) AS addresses`;
  expect(left).toEqual({ passkeys: 1, passwords: 0, addresses: 0 });
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`an invitation at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
      browser,
    }) => {
      const fits = async (page: Page, where: string) => {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: 800 });
        const { violations } = await new AxeBuilder({ page }).analyze();
        expect(violations, where).toEqual([]);
        const over = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(over, where).toBe(0);
        await byKeyboard(page, where);
      };
      await setUp(hallkeep, page);
      await page.goto(await withMore(hallkeep));
      await fits(page, "for someone who is asked what is theirs");
      await hallkeep.database`INSERT INTO person_emails (id, person_id, address, verified_at)
        SELECT gen_random_uuid(), id, 'late@example.com', now() FROM people`;
      await page.getByRole("button", { name: "Join as Robin Vega" }).click();
      await expect(page.getByText("Something here is new")).toBeVisible();
      await fits(page, "something is new");
      await page.getByRole("button", { name: "Join as Robin Vega" }).click();
      await fits(page, "what stops working");
      const long = `${"a-very-long-name".repeat(3)}@${"department.".repeat(5)}example.com`;
      const made = hallkeep.run("organization", "create", "Eastwind", "--owner", long);
      const link = linkIn(made);
      await page.goto(link);
      await page.getByText("I am not Robin Vega").click();
      await fits(page, "for someone who is signed in");
      const other = await somebody(browser);
      await other.goto(link);
      await other.getByText("I sign in here already").click();
      await fits(other, "for somebody new");
      await other.goto(`${hallkeep.address}/invitation/none`);
      await fits(other, "over");

      // For somebody who was there before.
      hallkeep.manage("northwind-dental");
      // An agent gets the link only when a person allows it, which is not what this is about.
      await hallkeep.agentsWaitForNobody();
      const invite = () =>
        linkIn(hallkeep.run("person", "invite", "sam@example.com", "--hand-me-the-link"));
      const sams = await somebody(browser);
      await sams.goto(invite());
      await sams.getByLabel("Your name").fill("Sam Ito");
      await sams.getByRole("button", { name: "Make your passkey" }).click();
      await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
      hallkeep.run("person", "end", "sam@example.com", "--yes");
      await other.goto(invite());
      await expect(other.getByRole("button", { name: "Sign in to join" })).toBeVisible();
      await expect(other.getByLabel("Your name")).toHaveCount(0);
      await fits(other, "for somebody who comes back");
      await other.getByText("I am new here, or cannot sign in that way any more").click();
      await expect(other.getByLabel("Your name")).toBeVisible();
      await fits(other, "for somebody who comes back without their passkey");
    });
  }
}

/** What somebody chose can be as long as a title may be, and have no space in it. */
for (const colorScheme of ["light", "dark"] as const) {
  test(`long titles leave the way in on the page at 320 px in ${colorScheme}`, async ({
    hallkeep,
    device: _,
    page,
    browser,
  }) => {
    await setUp(hallkeep, page);
    const app = await anApp(hallkeep);
    await hallkeep.agentsWaitForNobody();
    const link = linkIn(
      hallkeep.run("person", "invite", "sam@example.com", "--group", "staff", "--hand-me-the-link"),
    );
    const long = "Northwinddentalofthewesternvalley".repeat(3).slice(0, 80);
    await hallkeep.database`INSERT INTO outside_logins (id, organization_id, kind, title, disabled_at)
      SELECT id, id, 'google', ${`${long}A`}, NULL FROM organizations`;
    await hallkeep.database`UPDATE organizations SET title = ${`${long}B`},
      rules = '{"methods": ["passkey", "outside_login"], "second_step": false}'`;
    await hallkeep.database`UPDATE apps SET title = ${`${long}C`}`;
    const sams = await somebody(browser);
    await sams.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await sams.setViewportSize({ width: 320, height: 700 });
    await sams.goto(link);
    await expect(sams.getByText(`You can open ${long}C once you join.`)).toBeVisible();
    const fits = async (where: string) => {
      const { violations } = await new AxeBuilder({ page: sams }).analyze();
      expect(violations, where).toEqual([]);
      const wide = await sams.evaluate(() => document.documentElement.scrollWidth);
      expect(wide, where).toBe(320);
      if (process.env.LOOK)
        await sams.screenshot({ path: `shots/long-${where}-${colorScheme}.png`, fullPage: true });
    };
    const join = sams.getByRole("link", { name: `Join with ${long}A` });
    const box = async () => {
      const at = await join.boundingBox();
      const inside = await join.locator("span").boundingBox();
      if (at === null || inside === null) throw new Error("the button is not drawn");
      expect(at.x + at.width).toBeLessThanOrEqual(320);
      expect(inside.x + inside.width).toBeLessThanOrEqual(at.x + at.width);
    };
    await fits("beside-a-passkey");
    await box();
    await hallkeep.database`UPDATE organizations
      SET rules = '{"methods": ["outside_login"], "second_step": false}'`;
    await sams.reload();
    await fits("alone");
    await box();
    app.stop();
  });
}
