import type { Page } from "@playwright/test";
import { ask, held, listTitle, northwind, title } from "./console.ts";
import { Device } from "./device.ts";
import { expect, test } from "./hallkeep.ts";

test("what happened stays as the list, and one thing after another is opened from it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(home);
  // The thing beside has a log of its own, which comes after.
  const happened = page.locator(".log").first();
  const beside = page.locator("section.leaf-thing");
  const opened = beside.getByRole("heading", { level: 1 });
  // The last is from far down the list, which the page is scrolled to.
  for (const [handle, name] of [
    ["App Wiki", "Wiki"],
    ["Group Front desk", "Front desk"],
    ["App Grafana", "Grafana"],
  ] as const) {
    await happened.getByRole("button", { name: handle }).last().click();
    await expect(opened).toHaveText(name);
    await expect(opened).toBeInViewport();
    await expect(happened).toBeVisible();
    await expect(listTitle(page)).toHaveText(/happened today$/);
  }
  // One back, and it is Home as it was.
  await page.goBack();
  await expect(beside).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "What happened" })).toBeVisible();
});

test("on a phone what is chosen lies over the list, with the way back", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.setViewportSize({ width: 360, height: 780 });
  await page.goto(home);
  await page.locator(".log").getByRole("button", { name: "App Wiki" }).first().click();
  await expect(page.locator("section.leaf-thing h1")).toHaveText("Wiki");
  await expect(page.locator(".log").first()).toBeHidden();
  await page.getByRole("button", { name: "Back to Home" }).click();
  await expect(page.getByRole("heading", { name: "What happened" })).toBeVisible();
});

test("an owner with one passkey and nothing else is told what losing it would do", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(home);
  await expect(
    page.getByText("Without the device that holds it, you are locked out."),
  ).toBeVisible();
  await page.getByRole("link", { name: "Add another way in" }).click();
  await expect(page.getByRole("region", { name: "Your ways to sign in" })).toBeVisible();
});

// Refusal R69: sign-ins go on after its last day, so nobody would notice before the server has another.
test("that the certificate of a login by SAML ends is said until there is another", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const db = hallkeep.database;
  const certificate = (name: string, days: number) => db`INSERT INTO outside_certificates
      (organization_id, login_id, certificate, key_hash, ends_at)
    SELECT organization_id, id, convert_to(${name}, 'UTF8'), sha256(convert_to(${name}, 'UTF8')),
      now() + make_interval(days => ${days}) FROM outside_logins WHERE by_saml`;
  await db`INSERT INTO outside_logins (id, organization_id, kind, title, issuer, sign_in, disabled_at)
    SELECT gen_random_uuid(), id, 'saml', 'Company login', 'https://sso.example.com', 'https://sso.example.com/in', now()
    FROM organizations`;
  await certificate("first", 40);
  const told = page.getByText("The certificate of the login “Company login” ends on");
  const log = page.getByRole("heading", { name: "What happened" });
  // Nobody comes in by it.
  await page.goto(home);
  await expect(log).toBeVisible();
  await expect(told).toHaveCount(0);
  await db`UPDATE outside_logins SET disabled_at = NULL WHERE by_saml`;
  await page.reload();
  await expect(told).toBeVisible();
  await expect(told).toContainText("Sign-ins go on after this day.");
  await expect(title(page)).toHaveText(/to do$/);
  await certificate("next", 900);
  await page.reload();
  await expect(log).toBeVisible();
  await expect(told).toHaveCount(0);
});

test("that an address is not shown to be theirs is said once, until it is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(home);
  const owed = page.getByText("No app is told your address yet");
  await expect(owed).toBeVisible();
  // The button leads out of the console, to the page where the address is listed.
  await page.getByRole("link", { name: "Show that it is yours" }).click();
  await expect(page.getByRole("region", { name: "Your ways to sign in" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Send a code to it" })).toBeVisible();
  hallkeep.run("vouch", "robin@example.com", "--yes");
  await page.goto(home);
  await expect(page.getByRole("heading", { name: "What happened" })).toBeVisible();
  await expect(owed).toHaveCount(0);
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`Home at ${width} px in ${colorScheme}`, async ({ hallkeep, device: _, page }) => {
      const { home } = await northwind(hallkeep, page);
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await page.goto(home, { waitUntil: "networkidle" });
      await held(page, "home", `${width}-${colorScheme}`);
      await page.locator(".log").getByRole("button", { name: "App Grafana" }).last().click();
      await expect(page.locator("section.leaf-thing h1")).toHaveText("Grafana");
      await page.waitForLoadState("networkidle");
      await held(page, "home-open", `${width}-${colorScheme}`);
    });
  }
}

test("on a phone no link of Home moves once it is there to be pressed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.setViewportSize({ width: 360, height: 780 });
  // The log, which the title is made of, is slow to come.
  let comes = () => {};
  const held = new Promise<void>((done) => {
    comes = done;
  });
  await page.route("**/audit-log?*", async (route) => {
    await held;
    await route.continue();
  });
  await page.goto(home);
  await expect(title(page)).toHaveText("Today");
  const link = page.getByRole("link", { name: "Add an app", exact: true });
  await expect(link).toHaveCount(0);
  comes();
  await expect(link).toBeVisible();
  const at = await link.boundingBox();
  await page.waitForLoadState("networkidle");
  // What stands under it is theirs to do, and it says so.
  await expect(title(page)).toHaveText(/to do$/);
  expect(await link.boundingBox()).toEqual(at);
});

test("what waits in an app is named, with a button where it is to be tried again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // What an app does is hard to bring about, so the answer of the program is changed.
  const app = { id: "01900000-0000-7000-8000-000000000001", name: "chat", title: "Chat" };
  let tried = false;
  await page.route("**/api/v1/organizations/*/provisioning", (route) =>
    route.fulfill({
      json: {
        apps: tried
          ? []
          : [
              {
                app,
                stopped: null,
                waiting: 3,
                not_done: 1,
              },
              {
                app: { ...app, id: "01900000-0000-7000-8000-000000000002", title: "Wiki" },
                stopped: {
                  code: "app_provisioning_stopped",
                  detail: "The app refuses the token, so nothing more is asked of it.",
                  fix: "Make a new token in the app, and give it here.",
                },
                waiting: 0,
                not_done: 0,
              },
            ],
      },
    }),
  );
  await page.route("**/provisioning/again", (route) => {
    tried = true;
    return route.fulfill({ json: {} });
  });
  await page.goto(home);
  await expect(title(page)).toHaveText(/to do$/);
  await expect(page.getByText("2 accounts in Chat wait for an answer.")).toBeVisible();
  await expect(page.getByText("The app refuses the token, so nothing more is asked")).toBeVisible();
  await expect(page.getByRole("button", { name: "Try again in Wiki" })).toHaveCount(0);
  await page.getByRole("button", { name: "Try again in Chat" }).click();
  await expect(page.getByText("in Chat wait")).toHaveCount(0);
});

// Refusal R76: an admin sees to it, and cannot say that it is done.
test("after a restore Home says what is left to look at, until an owner says that it is done", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const told = (at: Page) => at.getByRole("region", { name: "Restored from a backup" });
  const settled = (at: Page) => expect(at.getByRole("heading", { name: "What happened" })).toBeVisible();
  await page.goto(home);
  await settled(page);
  await expect(told(page)).toHaveCount(0);

  await hallkeep.database`INSERT INTO audit_log (id, organization_id, kind, actor, details)
    SELECT gen_random_uuid(), id, 'database_restored', 'operator', '{"known_until": "2027-01-01T09:30:00Z",
      "sign_ins": 4, "keys": 3, "invitations": 2, "approvals": 1}' FROM organizations`;
  await page.reload();
  await expect(told(page)).toContainText("The newest thing in the backup is from");
  await expect(told(page).getByRole("listitem").first()).toContainText("Whoever has left since");
  await expect(title(page)).toHaveText(/to do$/);
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await held(page, "home-restored", `${width}-${colorScheme}`, true);
    }
  }

  await expect(told(page)).toContainText("Until then this stays here, but not after");
  // Each link leads to a page that is there, and what it opens as well.
  const links = told(page).getByRole("link");
  const pages = await links.evaluateAll((all) => all.map((one) => (one as HTMLAnchorElement).href));
  expect(pages.length).toBeGreaterThan(5);
  for (const one of pages) {
    const answer = await page.goto(one);
    expect(answer?.status(), one).toBe(200);
    await expect(title(page), one).not.toHaveText(/nothing|not found|is not here/i);
  }

  await page.goto(pages.find((one) => one.endsWith("ended=true")) ?? "");
  await expect(page.getByRole("checkbox", { name: "Also show who has left" })).toBeChecked();

  const context = await browser.newContext();
  const theirs = await context.newPage();
  await Device.in(context, theirs);
  await ask(page, hallkeep, "POST", "/invitations", { address: "pat@example.com" });
  await theirs.goto(await hallkeep.mailbox.invitation("pat@example.com"));
  await theirs.getByLabel("Your name").fill("Pat Moss");
  await theirs.getByLabel("Your name").press("Enter");
  await expect(theirs).toHaveURL(/\/apps$/);
  const [pat] = await hallkeep.database`SELECT id FROM memberships WHERE name = 'Pat Moss'`;
  await ask(page, hallkeep, "POST", `/people/${pat?.id}/roles`, { role: "admin" });
  await theirs.goto(home);
  await expect(told(theirs)).toContainText("An owner says when all of it was looked at.");
  await expect(told(theirs).getByRole("button")).toHaveCount(0);
  await context.close();

  await page.goto(home);
  await told(page).getByRole("button", { name: "Yes, all of it was looked at" }).click();
  await expect(told(page)).toHaveCount(0);
  await expect(page.locator(".log").first()).toContainText("said that all was looked at after the restore");
  await page.reload();
  await settled(page);
  await expect(told(page)).toHaveCount(0);
});
