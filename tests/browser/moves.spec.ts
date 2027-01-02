// The page on which an owner says yes to who comes from an authentik. The command that makes it is tested in
// crates/hallkeep/tests/command.rs; here its list is written as that command writes it.

import { randomBytes } from "node:crypto";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

const names = [
  "Kim Okafor",
  "Ana Lindqvist",
  "Jonas Weber",
  "Priya Raman",
  "Tom Halloran",
  "Mei Tanaka",
  "Luis Ortega",
  "Sara Nyberg",
  "David Cohen",
  "Ngozi Adeyemi",
  "Elena Petrova",
  "Bartholomew Featherstonehaugh-Wellington",
];
const day = (ago: number) => new Date(Date.now() - ago * 86_400_000).toISOString();
const id = (number: number) => `11d8a1a0-0000-4000-8000-${`${number}`.padStart(12, "0")}`;

function person(number: number) {
  const name = names[number] ?? `Person ${number}`;
  const login = name.toLowerCase().replaceAll(/[^a-z0-9]+/g, ".");
  const password = { rounds: 1_000_000, set_at: day(200) };
  return {
    name,
    address: `${login}@example.com`,
    address_here: null as string | null,
    login,
    login_here: null as { login: string; stays: unknown } | null,
    ids: { hashed_user_id: `hash-${number}` },
    comes_in: (number % 3 === 0
      ? { password_and_digits: { password, app: number } }
      : { password }) as unknown,
    here: "no",
  };
}

const app = (title: string, count: number) => ({
  app: title.toLowerCase(),
  name: title.toLowerCase(),
  title,
  open_there: count,
  open_here: count,
  only_there: [] as string[],
  closed_to: [] as string[],
  shut: [] as unknown[],
  ids: { kind: "hashed_user_id" } as unknown,
  tells_login: false,
  without: {} as Record<string, string>,
  lose_nothing: [] as string[],
  kept_otherwise: [] as unknown[],
  nobody_knows: [] as string[],
  perhaps_another: null as unknown,
});

/** So many with a password each, and three apps. Nothing is odd. */
function list(count: number) {
  const people = Array.from({ length: count }, (_, number) => [id(number), person(number)] as const);
  return {
    // `MoveList::PAGE`: a list of another page is not shown.
    page: 5,
    from: "https://authentik.example.com",
    release: "2026.11.1",
    people: Object.fromEntries(people),
    stay: [] as unknown[],
    owners_wait: [] as unknown[],
    came_before: [] as unknown[],
    changed: {
      since: day(365),
      people: [] as unknown[],
      signed_up: [] as unknown[],
      before: [] as string[],
      logins: [] as string[],
      wrote_logins: [] as string[],
    },
    apps: [app("Wiki", count), app("Grafana", count), app("Nextcloud", count)],
    let_past: [] as unknown[],
    unused_days: 90,
    login: { everybody_may: [] as string[], has_no_end: false },
  };
}

/** The same with something of every kind. */
function odd() {
  const all = list(12);
  const of = (number: number) => all.people[id(number)] as ReturnType<typeof person>;
  const changed = (number: number, ago: number) => ({ person: id(number), at: day(ago) });
  all.changed.people = [changed(1, 2), changed(11, 40), changed(5, 200)];
  all.changed.signed_up = [changed(8, 20)];
  all.changed.before = [id(9), id(10)];
  all.changed.logins = [id(8), id(9), id(10)];
  all.changed.wrote_logins = [id(8)];
  all.login = { everybody_may: ["make things in the schema public"], has_no_end: true };
  all.owners_wait = [{ name: "Noor Haddad", address: "noor.haddad@example.com" }];
  all.came_before = [
    { name: "Vera Holt", address: "vera.holt@example.com", login_here: "vholt", login: "vera" },
    { name: "Nils Berg", address: "nils.berg@example.com", login_here: "nberg", login: null },
  ];
  of(2).here = "member";
  of(9).here = "waits";
  of(9).address_here = "ngozi@example.com";
  of(11).here = "came";
  of(11).login_here = { login: "boss", stays: { told: [{ name: "nextcloud", title: "Nextcloud" }] } };
  of(5).here = "waits";
  of(5).login_here = { login: "old.name", stays: null };
  of(7).login = "snyberg";
  of(3).comes_in = { letter: "beside" };
  of(4).comes_in = { letter: "no_password" };
  const stays = (name: string, why: string) => {
    const login = name.toLowerCase().replace(" ", ".");
    return { person: null, name, login, address: `${login}@example.com`, why };
  };
  all.stay = [
    stays("Rosa Marin", "writes_address"),
    stays("Otto Brandt", "locked"),
    stays("Ivy Chen", "disabled"),
  ];
  all.let_past = [
    { flow: "only-staff", called: "Staff only", turns_away: ["It asks for a group."], apps: ["Wiki"] },
  ];
  const [wiki, grafana, nextcloud] = all.apps as [
    ReturnType<typeof app>,
    ReturnType<typeof app>,
    ReturnType<typeof app>,
  ];
  wiki.without = { [id(6)]: "alike", [id(7)]: "alike" };
  wiki.perhaps_another = {
    title: "Staff handbook",
    here: { oidc: ["https://handbook.example.com/oauth/callback"] },
    there: { oidc: ["https://wiki.example.com/auth/openid-connect/callback"] },
    id: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    get_ids: 10,
    kept: 0,
  };
  grafana.ids = { nobody: "login_can_change" };
  nextcloud.open_here = 11;
  nextcloud.only_there = [id(6)];
  nextcloud.closed_to = [id(6)];
  nextcloud.tells_login = true;
  nextcloud.without = { [id(11)]: "came_with_another_login" };
  nextcloud.nobody_knows = [id(9), id(10)];
  const kept = (name: string, number: number, there: string | null, now_of: string | null) => ({
    person: id(number),
    name,
    address: `${name.toLowerCase().replace(" ", ".")}@example.com`,
    id_here: "desk@example.com",
    id_there: there,
    now_of,
    told: true,
    put_right: false,
  });
  nextcloud.kept_otherwise = [
    kept("Omar Diallo", 9, "omar@example.com", "Bartholomew Featherstonehaugh-Wellington"),
    kept("Rosa Marin", 50, null, null),
    { ...kept("Priya Raman", 4, "priya@example.com", null), told: false, put_right: true },
  ];
  return all;
}

/** Keeps the list as `hallkeep import authentik people` does, and gives the address of its page. */
async function shows(hallkeep: Hallkeep, shown: object): Promise<string> {
  const move = crypto.randomUUID();
  await hallkeep.database`INSERT INTO moves (id, organization_id, print, shown, made_at, expires_at)
    SELECT ${move}, id, ${randomBytes(32)}, ${hallkeep.database.json(shown as never)}, now(),
      now() + interval '1 day' FROM organizations`;
  return `${hallkeep.address}/moves/northwind-dental/${move}`;
}

const heading = (page: Page) => page.getByRole("heading", { level: 1 });

test("an owner reads who comes and says yes with the keyboard alone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(await shows(hallkeep, list(12)));
  await expect(heading(page)).toHaveText("Copy 12 people from your old login to the new one?");
  await expect(page.getByText("Nothing changes for anybody tomorrow.")).toBeVisible();
  // A small firm with nothing odd has little to read.
  await expect(page.getByRole("heading", { level: 2 })).toHaveText([
    "What only you can say",
    "What cannot be undone",
    "What can be undone, and until when",
  ]);
  await expect(page.getByRole("heading", { level: 3 })).toHaveText([
    "Who comes",
    "How they get in the first time",
    "What they find in their apps",
  ]);
  await expect(page.getByText("kim.okafor@example.com").first()).toBeVisible();
  await page.getByRole("button", { name: "Yes, copy 12 people" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Robin Vega said yes just now.")).toBeVisible();
  await expect(page.getByRole("button")).toHaveCount(0);
});

test("a very long list has pages of its own", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  const at = await shows(hallkeep, list(501));
  await page.goto(at);
  await expect(page.getByText("kim.okafor@example.com")).toBeHidden();
  const all = page.getByRole("link", { name: "Read all 501 names" });
  await all.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Kim Okafor")).toBeVisible();
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations).toEqual([]);
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`it can be read at ${width} px in ${colorScheme}`, async ({ hallkeep, device: _, page }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await setUp(hallkeep, page);
      const look = async (name: string) => {
        const { violations } = await new AxeBuilder({ page }).analyze();
        expect(violations).toEqual([]);
        const wide = await page.evaluate(() => document.documentElement.scrollWidth);
        expect(wide).toBeLessThanOrEqual(width);
        if (process.env.SHOTS === undefined) return;
        await page.evaluate(() => document.fonts.ready);
        // As it reads for somebody who sees the picture, and not where the test runs.
        const here = new URL(hallkeep.address).host;
        await page.getByText(here, { exact: true }).evaluateAll((all) => {
          for (const one of all) one.textContent = "login.example.com";
        });
        await page.screenshot({ path: `shots/${name}-${width}-${colorScheme}.png`, fullPage: true });
      };
      await page.goto(await shows(hallkeep, list(12)));
      await look("move");
      const at = await shows(hallkeep, odd());
      await page.goto(at);
      await expect(page.getByText("signs in at the old login as snyberg").first()).toBeVisible();
      await expect(page.getByText('First read the 10 things marked "Look at this before you say yes"')).toBeVisible();
      await expect(page.getByText("can wait until an app is switched, but no longer")).toBeVisible();
      const wrong = "What was copied for Nextcloud is not right any more for 1 person";
      await expect(page.getByText(wrong).first()).toBeVisible();
      // Each thing to look at is one step from the yes, and the yes is in reach from there.
      // With so many the links are closed, and the yes is on the first screen where it stands beside the page.
      const yes = page.getByRole("button", { name: "Yes, copy 12 people" });
      if (width > 360) await expect(yes).toBeInViewport({ ratio: 1 });
      for (const show of await page.locator(".looked > summary").all()) await show.click();
      const leads = page.getByRole("link", { name: "2 people keep another sign-in name here" });
      await leads.click();
      await expect(page.locator("summary", { hasText: "2 people keep another sign-in name here" })).toBeInViewport();
      if (width > 360) {
        const before = await page.evaluate(() => scrollY);
        await yes.focus();
        await expect(yes).toBeInViewport();
        expect(await page.evaluate(() => scrollY)).toBe(before);
      } else {
        // On a phone it is far below, and each thing leads back to it.
        const there = page.locator("details", { hasText: "2 people keep another sign-in name here" });
        await there.getByRole("link", { name: "Back to your answer" }).click();
        await expect(yes).toBeInViewport();
      }
      await look("move-odd");
      const closed = page.locator("details:not([open]) > summary");
      while ((await closed.count()) > 0) await closed.first().click();
      await expect(page.getByText("wrote this sign-in name themselves").first()).toBeVisible();
      await look("move-odd-open");
      await page.getByRole("button", { name: "Yes, copy 12 people" }).click();
      await page.getByText("said yes just now").waitFor();
      await look("move-answered");
    });
  }
}
