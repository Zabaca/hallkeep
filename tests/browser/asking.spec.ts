// Asking for access to an app where it did not open, and the answer in the console.

import type { Browser, Page } from "@playwright/test";
import { App } from "./app.ts";
import { ask, held, northwind, title } from "./console.ts";
import { Device, linkIn } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

/** A member who belongs to no group, at a device of their own. */
async function sam(hallkeep: Hallkeep, browser: Browser): Promise<Page> {
  await hallkeep.agentsWaitForNobody();
  const link = linkIn(hallkeep.run("person", "invite", "sam@example.com", "--hand-me-the-link"));
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  await page.goto(link);
  await page.getByLabel("Your name").fill("Sam Ito");
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/apps`);
  return page;
}

/** The page of whoever asks, on a phone and on a desk. */
async function plainToRead(page: Page, name: string) {
  for (const width of [360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await held(page, name, `${width}`, true);
  }
}

test("somebody asks with one press, and an admin lets them in with one", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  hallkeep.run("vouch", "robin@example.com", "--yes");
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  const sams = await sam(hallkeep, browser);
  await sams.goto(app.address);
  await expect(sams).toHaveURL(/\/no-access\?request=/);
  await plainToRead(sams, "ask");
  // With the keyboard alone.
  await sams.getByLabel("Why do you need it? (optional)").focus();
  await sams.keyboard.type("For <b>June</b>");
  await sams.keyboard.press("Enter");
  await expect(sams.getByText("You asked for Wiki on")).toBeVisible();
  await expect(sams.getByRole("button", { name: "Ask for access" })).toHaveCount(0);
  await plainToRead(sams, "asked");
  const asked = sams.url();

  const rules = `${hallkeep.address}/api/v1/organizations/northwind-dental/rules`;
  const version = (await page.request.get(rules)).headers()["etag"] ?? "";
  const changed = await page.request.patch(rules, {
    headers: { origin: hallkeep.address, "if-match": version },
    data: { second_step: true },
  });
  expect(changed.ok(), await changed.text()).toBe(true);

  await page.goto(await hallkeep.mailbox.console("robin@example.com"));
  await expect(title(page)).toHaveText("One request waits");
  await expect(page.getByText("They wrote: “For <b>June</b>”")).toBeVisible();
  await expect(
    page.getByText(/Sam Ito \(sam@example\.com\) asks for access to .*Wiki/),
  ).toBeVisible();
  // The link of the invitation was passed on by hand.
  await expect(page.getByText("Nothing here shows that this address is theirs.")).toBeVisible();
  const give = page.getByRole("button", { name: "Give access" });
  // It waits for what is asked besides to be read.
  await expect(give).toBeEnabled();
  await give.focus();
  await page.keyboard.press("Enter");
  const said = page.getByText("You said yes. Sam Ito (sam@example.com) can open Wiki.");
  await expect(said).toBeVisible();
  await expect(said).toBeFocused();
  // What else is asked of whoever was let in.
  await expect(page.getByText("A second step is asked for here")).toBeVisible();
  // Nobody waits any more, and the title says what is under it now.
  await expect(title(page)).toHaveText("One thing to do");

  // The answer is where it was promised, with the way into the app.
  await sams.goto(`${hallkeep.address}/apps`);
  await expect(sams.getByText("You asked for Wiki, and the answer is yes")).toBeVisible();
  await plainToRead(sams, "yes-apps");
  await sams.goto(asked);
  await expect(sams.getByRole("heading", { name: "Wiki is open to you" })).toBeVisible();
  await plainToRead(sams, "yes");
  await sams.getByRole("link", { name: "Open Wiki" }).focus();
  await sams.keyboard.press("Enter");
  await expect(sams.getByText("Hello Sam Ito")).toBeVisible();
  await sams.goto(`${hallkeep.address}/apps`);
  await expect(sams.getByText("You asked for")).toHaveCount(0);
  await expect(sams.getByText("Opens at its own address")).toBeVisible();
  app.stop();
});

test("a no is written with its reason, and read by whoever asked", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  const sams = await sam(hallkeep, browser);
  await sams.goto(app.address);
  await sams.getByRole("button", { name: "Ask for access" }).click();
  await expect(sams.getByText("You asked for Wiki on")).toBeVisible();

  await expect(async () => {
    await page.goto(`${hallkeep.address}/console/northwind-dental`);
    await expect(title(page)).toHaveText("One request waits", { timeout: 1_000 });
  }).toPass({ timeout: 15_000 });
  await page.getByRole("button", { name: "Say no" }).click();
  const why = page.getByLabel("Why not? (optional)");
  await expect(why).toBeFocused();
  // Not said yet: it can be left as it was.
  await page.getByRole("button", { name: "Not now" }).click();
  await expect(page.getByRole("button", { name: "Give access" })).toBeVisible();
  await page.getByRole("button", { name: "Say no" }).click();
  // As a person types. An Enter in the frame in which the question opens would be the second of a pair, and does nothing.
  await why.pressSequentially("The <i>office</i> looks after that.", { delay: 25 });
  await expect(page.getByRole("button", { name: "Say no" })).toBeEnabled();
  await why.press("Enter");
  await expect(page.getByText("You said no.")).toBeVisible();

  await sams.goto(`${hallkeep.address}/apps`);
  await expect(sams.getByText("The answer was no, on")).toBeVisible();
  await expect(sams.getByText("The <i>office</i> looks after that.")).toBeVisible();
  await expect(sams.getByText("You can ask again from")).toBeVisible();
  await expect(sams.getByText("Robin")).toHaveCount(0);
  await expect(sams.getByRole("button", { name: /^Ask for/ })).toHaveCount(0);
  await plainToRead(sams, "no");
  app.stop();
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`who waits at ${width} px in ${colorScheme}`, async ({ hallkeep, device: _, page }) => {
      const { home, people, apps } = await northwind(hallkeep, page);
      const waits = async (person: string, app: string, why: string | null) => {
        await hallkeep.database`INSERT INTO access_requests
            (id, organization_id, app_id, membership_id, person_id, why, created_at, expires_at)
          SELECT uuidv7(), organization_id, ${apps.get(app) ?? ""}, id, person_id, ${why}, now(),
            now() + interval '30 days'
          FROM memberships WHERE id = ${people.get(person) ?? ""}`;
      };
      await waits("Tomas Lind", "patient-recall", "I call them back while Ana is away.");
      await waits("Sam Whitlock", "grafana", null);
      await waits("Priya Natarajan", "patient-recall", "x".repeat(300));
      for (const name of ["Ana Duarte", "Jonas Weber", "Tomas Lind"])
        await waits(name, "grafana", null);
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await page.goto(home, { waitUntil: "networkidle" });
      // From the top: a click that waits for its button scrolls to and fro, and what the bar at the foot then covers by half
      // is held too small.
      const see = async (name: string) => {
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, name, `${width}-${colorScheme}`, true);
      };
      await expect(title(page)).toHaveText("Six requests wait");
      await expect(page.getByRole("button", { name: "Give access" })).toHaveCount(5);
      await see("home-waits");
      await page.getByRole("button", { name: "Show 1 more" }).click();
      await expect(page.getByRole("button", { name: "Give access" })).toHaveCount(6);
      await page.getByRole("button", { name: "Say no" }).nth(1).click();
      await expect(page.getByLabel("Why not? (optional)")).toBeFocused();
      await see("home-no");
      await page.getByLabel("Why not? (optional)").fill("a".repeat(301));
      await page.getByRole("form").getByRole("button", { name: "Say no" }).click();
      await expect(page.getByRole("alert")).toBeVisible();
      await see("home-no-wrong");
      await page.getByRole("button", { name: "Give access" }).first().click();
      await expect(
        page.getByText(/^You said yes\. Tomas Lind \(.+@.+\) can open Patient recall\./),
      ).toBeVisible();
      await expect(title(page)).toHaveText("Five requests wait");
      await see("home-answered");
      // Somebody else was sooner.
      const { items } = await ask<{ items: { id: string }[] }>(
        page,
        hallkeep,
        "GET",
        "/access-requests",
      );
      const last = items.at(-1)?.id ?? "";
      await ask(page, hallkeep, "POST", `/access-requests/${last}/decline`, {});
      await page.getByRole("button", { name: "Give access" }).last().click();
      await expect(page.getByText("Someone else may have answered it")).toBeVisible();
      await see("home-sooner");
    });
  }
}
