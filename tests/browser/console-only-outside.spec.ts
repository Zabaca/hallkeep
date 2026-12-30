// Ticket 44, part 5: everybody has to come through the outside login, but for the owners who are named. What it does is
// read above the button, at a phone's width and at a desk's, light and dark, held to the rules.

import type { Page } from "@playwright/test";
import { beside, held, northwind, pressedAsSoonAs } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1280, height: 800 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1280]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await held(page, name, `${width}-${colorScheme}`, true);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

test("everybody comes through the outside login, but for the owners who are named", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const made = await page.request.post(at, {
    headers: { origin: hallkeep.address },
    data: { kind: "google", only_domain: "example.com", client_id: "hallkeep", client_secret: "s" },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const { id } = await made.json();
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey", "outside_login"], "second_step": false}'`;
  await hallkeep.database`UPDATE outside_logins SET tried_at = now(), disabled_at = NULL WHERE id = ${id}`;
  // A second owner, who can be named or not.
  await hallkeep.database`INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m
    JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner'
    WHERE m.name = 'Sam Whitlock'`;

  const page5 = beside(page);
  await page.goto(`${home}/settings?open=setting.signin`);
  await expect(page5).toContainText("Everybody must come through Google");
  const owners = page.getByRole("group", { name: "Owners who get in without Google" });
  await expect(owners.getByRole("checkbox")).toHaveCount(2);
  const own = owners.getByRole("checkbox", { name: "Robin Vega (you)" });
  await expect(own).toBeChecked();
  await expect(own).toBeDisabled();
  // Not ready yet: it says what is missing, and has no button.
  await expect(page5).toContainText("You did not sign in by the organization's own outside login");
  const make = page.getByRole("button", { name: "Make everybody come through Google" });
  await expect(make).toHaveCount(0);
  await shown(page, "only-outside-not-ready");

  // Left alone among the ways, another login takes the owners to be named, which is done below.
  await page.getByRole("checkbox", { name: "A passkey" }).uncheck();
  await expect(page5).toContainText("an owner does it below");
  await page.getByRole("button", { name: "Put it back as it was" }).click();

  // Everybody has been here for long, and the first owner's account is connected.
  await hallkeep.database`UPDATE memberships SET created_at = now() - interval '30 days'`;
  await hallkeep.database`INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject,
      connected_at)
    SELECT gen_random_uuid(), m.organization_id, m.person_id, ${id}::uuid, 'https://accounts.google.com', 'one', now()
    FROM memberships m WHERE m.name = 'Robin Vega'`;
  await hallkeep.database`INSERT INTO session_proofs (id, session_id, person_id, method,
      organization_id, proven_at, outside_login_id, outside_edition)
    SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', e.organization_id, now(),
      e.login_id, e.edition
    FROM sessions s, outside_editions e WHERE s.revoked_at IS NULL`;
  await page.goto(`${home}/settings?open=setting.signin`);
  await expect(page5).toContainText(
    "6 people have never come in by Google. Those not named here have to do so next.",
  );
  await expect(page5).toContainText(
    "opens only to the owners who are named here, and to whoever also shows something of their own",
  );
  await shown(page, "only-outside-ready");
  await owners.getByRole("checkbox", { name: "Sam Whitlock" }).check();
  await make.press("Enter");
  await expect(page5).toContainText("Everybody has to come through Google.");
  // The button is gone, and the keyboard is at the top of what stands there now.
  await expect(page5).toBeFocused();
  const [{ rules }] = await hallkeep.database`SELECT rules FROM organizations`;
  expect(rules.methods).toEqual(["outside_login"]);
  expect(rules.owners_with_passkey).toHaveLength(2);
  await shown(page, "only-outside-stands");

  // The names change by the same word while it stands.
  const save = page.getByRole("button", { name: "Save who gets in without it" });
  await expect(save).toHaveCount(0);
  await owners.getByRole("checkbox", { name: "Sam Whitlock" }).uncheck();
  await save.press("Enter");
  const stored = async () => {
    const [row] = await hallkeep.database`SELECT rules FROM organizations`;
    return row?.rules.owners_with_passkey.length;
  };
  await expect.poll(stored).toBe(1);
  await expect(save).toHaveCount(0);
  await expect(page5).toBeFocused();

  // Another owner names somebody meanwhile. The Save says so, reads again and sends nothing, and the tick that was
  // made here is laid over what stands now. A second press right after is none.
  const sam = owners.getByRole("checkbox", { name: "Sam Whitlock" });
  await hallkeep.database`INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m
    JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner'
    WHERE m.name = 'Ana Duarte'`;
  await page.reload();
  await owners.getByRole("checkbox", { name: "Ana Duarte" }).check();
  await expect(save).toBeVisible();
  await hallkeep.database`UPDATE organizations SET version = version + 1, rules = jsonb_set(rules,
    '{owners_with_passkey}', (SELECT jsonb_agg(id) FROM memberships WHERE name IN ('Robin Vega', 'Sam Whitlock')))`;
  let sent = 0;
  page.on("request", (one) => {
    if (one.method() === "PATCH") sent += 1;
  });
  await save.click();
  await pressedAsSoonAs(page, "It was changed since you read it.", "Save who gets in without it");
  await expect(sam).toBeChecked();
  expect(sent).toBe(1);
  await page.waitForTimeout(700);
  await save.click();
  await expect.poll(stored).toBe(3);
});
