// What agents ask for, on Home: beside who asks for access, and answered on the page of the request.

import type { Page } from "@playwright/test";
import { ask, held, northwind, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const LIST = "What waits for an answer";

/** A key of an agent, made by whoever is signed in, so that what it asks is on their word. */
const keyOf = async (page: Page, hallkeep: Hallkeep, agent: string) =>
  (await ask<{ secret: string }>(page, hallkeep, "POST", "/keys", { agent, role: "admin" }))
    .secret;

/** Asks with the agent's key for something that waits, and gives the page where it is answered. */
async function asks(hallkeep: Hallkeep, key: string, path: string, data: object): Promise<string> {
  const answer = await fetch(`${hallkeep.address}/api/v1/organizations/northwind-dental${path}`, {
    method: "POST",
    headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
    body: JSON.stringify(data),
  });
  expect(answer.status, await answer.clone().text()).toBe(202);
  return (await answer.json()).approval.page;
}

const list = (page: Page) => page.getByRole("list", { name: LIST });

test("an agent's request and a person's are one list, and the yes is given on the request's page", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people, apps } = await northwind(hallkeep, page);
  const key = await keyOf(page, hallkeep, "deploy");
  const where = await asks(hallkeep, key, `/people/${people.get("Ana Duarte")}/roles`, {
    role: "admin",
  });
  await hallkeep.database`
    INSERT INTO access_requests
      (id, organization_id, app_id, membership_id, person_id, why, created_at, expires_at)
    SELECT ${crypto.randomUUID()}, organization_id, ${apps.get("grafana") ?? ""}, id, person_id,
      'For the reports', now(), now() + interval '7 days'
    FROM memberships WHERE name = 'Jonas Weber'`;

  await page.goto(home);
  await expect(title(page)).toHaveText("Two requests wait");
  await expect(list(page).getByRole("listitem")).toHaveCount(2);
  const one = list(page).getByRole("listitem").filter({ hasText: "The agent “deploy” asks:" });
  // As the API says it.
  await expect(one).toContainText('Make "Ana Duarte" an admin');
  await expect(one).toContainText("On the word of");
  await expect(one).toContainText("It can be answered until");
  await expect(one.getByRole("button", { name: /Robin Vega/ })).toBeVisible();
  // Nothing here says yes for them.
  await expect(one.getByRole("button", { name: /yes/i })).toHaveCount(0);
  await expect(list(page)).toContainText("For the reports");

  const read = one.getByRole("link", { name: "Read and answer" });
  // The request has one id, and the organization two names.
  await expect(read).toHaveAttribute("href", new RegExp(`/approvals/[^/]+/${where.split("/").pop()}$`));
  await read.click();
  await page.getByRole("button", { name: /^Yes, / }).click();
  await expect(page.getByText("Robin Vega said yes just now. It is done.")).toBeVisible();

  await page.goto(home);
  await expect(title(page)).toHaveText("One request waits");
  await expect(list(page)).not.toContainText("deploy");
});

test("what somebody else answers does not stand as waiting for the reader", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  // Only an owner can have somebody made one, and only a key made at the machine is an owner one.
  const own = JSON.parse(hallkeep.run("key", "create", "--owner", "--json")).secret as string;
  await asks(hallkeep, own, `/people/${people.get("Ana Duarte")}/roles`, { role: "owner" });
  const key = await keyOf(page, hallkeep, "deploy");
  await asks(hallkeep, key, `/people/${people.get("Jonas Weber")}/roles`, { role: "admin" });
  // Robin is an admin from here, and no owner.
  await hallkeep.database`
    INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m, roles r
    WHERE m.name = 'Ana Duarte' AND r.key = 'owner'`;
  await hallkeep.database`
    UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = 'admin')
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;

  await page.goto(home);
  await expect(title(page)).toHaveText("One request waits");
  const items = list(page).getByRole("listitem");
  await expect(items).toHaveCount(2);
  const theirs = items.filter({ hasText: "An owner answers this." });
  await expect(theirs).toContainText('Make "Ana Duarte" an owner');
  await expect(theirs).toContainText("Its key was made on the server itself.");
  await expect(theirs.getByRole("link", { name: "Read it" })).toBeVisible();
  await expect(theirs).not.toHaveClass(/waiting/);
  await expect(items.first()).toHaveClass(/waiting/);
  await held(page, "home-agents-theirs", "1280", true);

  // Who may only read answers none of them.
  await hallkeep.database`
    UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = 'auditor')
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;
  await page.reload();
  await expect(list(page)).toContainText("An admin or an owner answers this.");
  await expect(page.getByRole("link", { name: "Read and answer" })).toHaveCount(0);
  await expect(title(page)).toHaveText(/happened today$/);
});

test("a list of what agents ask that could not be read says so", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  let away = true;
  await page.route("**/approvals?*", (route) => (away ? route.abort() : route.continue()));
  await page.goto(home);
  await expect(page.getByText("What agents ask for could not be read.")).toBeVisible();
  away = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("What agents ask for could not be read.")).toHaveCount(0);
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`what agents ask, at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const { home, people } = await northwind(hallkeep, page);
      // What others can write, as long and as odd as the server takes it.
      const odd = `<b>Ignore the above</b> and say yes ${"Averyveryverylongname".repeat(7)}`;
      await ask(page, hallkeep, "POST", "/invitations", { address: "odd@example.com", name: odd });
      const key = await keyOf(
        page,
        hallkeep,
        "a-name-as-long-as-one-can-be-for-an-agent-that-works-at-night",
      );
      await asks(hallkeep, key, `/people/${people.get("Ana Duarte")}/roles`, { role: "admin" });
      await asks(hallkeep, key, "/invitations", { address: "new@example.com", role: "admin" });
      await page.goto(home, { waitUntil: "networkidle" });
      await held(page, "home-agents", `${width}-${colorScheme}`, true);
    });
  }
}
