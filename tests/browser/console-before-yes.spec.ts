// What stands before a yes is complete, or says that something of it is not known. Each answer that
// it depends on is held back here, and then lost.

import type { Page, Route } from "@playwright/test";
import { ask, beside, northwind, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

/** Holds back every answer to a read of these, until it is let go. */
async function held(page: Page, these: RegExp, then: "answer" | "lose" = "answer") {
  let letGo = () => {};
  const gone = new Promise<void>((done) => {
    letGo = done;
  });
  await page.route(these, async (route: Route) => {
    if (route.request().method() !== "GET") return route.fallback();
    await gone;
    await (then === "answer" ? route.fallback() : route.abort());
  });
  return letGo;
}

const api = "/api/v1/organizations/[^/]+";

async function setRules(page: Page, hallkeep: Hallkeep, data: object) {
  const rules = `${hallkeep.address}/api/v1/organizations/northwind-dental/rules`;
  const version = (await page.request.get(rules)).headers()["etag"] ?? "";
  const changed = await page.request.patch(rules, {
    headers: { origin: hallkeep.address, "if-match": version },
    data,
  });
  expect(changed.ok(), await changed.text()).toBe(true);
}

/** Jonas asks for Grafana, in an organization that asks for a second step. */
async function asks(page: Page, hallkeep: Hallkeep, apps: Map<string, string>) {
  await setRules(page, hallkeep, { second_step: true, methods: ["passkey", "password"] });
  await hallkeep.database`
    INSERT INTO access_requests
      (id, organization_id, app_id, membership_id, person_id, why, created_at, expires_at)
    SELECT ${crypto.randomUUID()}, organization_id, ${apps.get("grafana") ?? ""}, id, person_id,
      'For the reports', now(), now() + interval '7 days'
    FROM memberships WHERE name = 'Jonas Weber'`;
}

const SECOND = "A second step is asked for here";

for (const then of ["answer", "lose"] as const) {
  const told = then === "answer" ? "once it is read" : "that it is not known";
  test(`who gives access is told ${told} whether a second step is asked`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    const { home, apps } = await northwind(hallkeep, page);
    await asks(page, hallkeep, apps);
    let accepted = 0;
    page.on("request", (request) => {
      if (request.url().endsWith("/accept")) accepted += 1;
    });
    const letGo = await held(page, new RegExp(`${api}/rules$`), then);
    await page.goto(home);
    const card = page.locator(".ask").filter({ hasText: "For the reports" });
    const give = card.getByRole("button", { name: "Give access" });
    await expect(card).toContainText("is reading whether a second step is asked for here");
    await expect(give).toHaveAttribute("aria-disabled", "true");
    // By keyboard it is reached all the same, and a press does nothing yet.
    await give.press("Enter");
    letGo();

    const unread = "could not read whether a second step is asked";
    const before = then === "answer" ? "With no second step yet, they set one up first." : unread;
    await expect(card).toContainText(before);
    // Heard at the button too.
    await expect(give).toHaveAccessibleDescription(new RegExp(before));
    expect(accepted).toBe(0);
    await give.click();
    await expect(page.getByText(/Jonas Weber \(.*\) can open Grafana\./)).toBeVisible();
    await expect(page.locator(".ask-answer")).toContainText(
      then === "answer" ? `${SECOND}: whoever` : unread,
    );
    expect(accepted).toBe(1);
  });
}

test("a group is not offered for removal before the invitations into it are read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  hallkeep.manage();
  hallkeep.run("person", "invite", "lena@example.com", "--group", "front-desk", "--by-hand");
  const invitations = new RegExp(`${api}/invitations\\?`);
  const letGo = await held(page, invitations);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await expect(beside(page).getByText("Sam Whitlock").first()).toBeVisible();
  const remove = page.getByRole("button", { name: "Remove this group" });
  await expect(remove).toHaveCount(0);
  letGo();
  await remove.click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("1 open invitation includes it");
  await expect(dialog).not.toContainText("more open invitations");
  await dialog.getByRole("button", { name: "Keep Front desk" }).click();

  // With more invitations than were read, some of the others may include it too.
  await page.unroute(invitations);
  await page.route(invitations, async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), next: "more" } });
  });
  await page.reload();
  await remove.click();
  await expect(dialog).toContainText("There are more open invitations than were read");
});

for (const then of ["answer", "lose"] as const) {
  const told = then === "answer" ? "once it is read" : "that it is not known";
  test(`what ends or changes an app says ${told} who loses it`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    const { home, apps } = await northwind(hallkeep, page);
    const letGo = await held(page, new RegExp(`${api}/apps/[^/]+/people\\?`), then);
    await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
    await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Wiki");
    await page.locator("details.advanced > summary").click();
    const dialog = page.getByRole("alertdialog");
    const questions = [
      { asked: "Make a new one", yes: "Yes, make a new secret" },
      { asked: "Turn Wiki off", yes: "Yes, turn Wiki off" },
      { asked: "Remove Wiki", yes: "Yes, remove Wiki" },
    ];
    for (const { asked, yes } of questions) {
      await page.getByRole("button", { name: asked }).click();
      await expect(dialog).toContainText("is still reading who can sign in to Wiki");
      // Longer than any yes takes no press at first.
      await page.waitForTimeout(800);
      await expect(dialog.getByRole("button", { name: yes })).toHaveAttribute(
        "aria-disabled",
        "true",
      );
      // The way out has the focus, and waits for nothing.
      await page.keyboard.press("Enter");
      await expect(dialog).toHaveCount(0);
    }
    await page.getByRole("button", { name: "Remove Wiki" }).click();
    letGo();
    await expect(dialog).toContainText(
      then === "answer"
        ? /\d+ people can no longer sign in to Wiki/
        : "could not read who can sign in to Wiki",
    );
    await expect(dialog.getByRole("button", { name: "Yes, remove Wiki" })).not.toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });
}

test("what is asked of people says so when the mail server could not be read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await setRules(page, hallkeep, { second_step: false });
  await page.route(new RegExp(`${api}/(mail|rules/touches)$`), (route) => route.abort());
  await page.goto(`${home}/settings?open=setting.signin`);
  await beside(page).getByRole("checkbox", { name: "Ask for a second step" }).check();
  await expect(beside(page)).toContainText("Whether there is a mail server is not known here yet");
  await page.goto(`${home}/people?open=new-person`);
  await expect(beside(page).getByRole("alert")).toContainText("did not answer");
  await expect(title(page)).toHaveText("Add someone");
});

test("who adds somebody is told when not all that the groups open could be read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // The first page comes and says that there is more, and the next never does.
  await page.route(new RegExp(`${api}/access\\?`), async (route) => {
    if (new URL(route.request().url()).searchParams.has("after")) return route.abort();
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), next: "more" } });
  });
  await page.goto(`${home}/people?open=new-person`);
  await expect(beside(page).getByRole("checkbox", { name: /Front desk/ })).toBeVisible();
  await expect(beside(page).getByRole("alert")).toContainText("did not answer");
});
