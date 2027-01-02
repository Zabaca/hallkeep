// The console with something in it, for its tests.

import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";
import { type Hallkeep, setUp, test } from "./hallkeep.ts";

export const title = (page: Page) => page.getByRole("heading", { level: 1 });
export const beside = (page: Page) => page.locator("section.leaf-thing");
/** The heading of the list while something is open beside it: the page's first is that of what is open. */
export const listTitle = (page: Page) => page.locator(".leaf-list h2.as-h1");

/** Asks the API as the person who is signed in in this browser. */
export async function ask<T = { id: string }>(
  page: Page,
  hallkeep: Hallkeep,
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE",
  path: string,
  data?: object,
): Promise<T> {
  const answer = await page.request.fetch(
    `${hallkeep.address}/api/v1/organizations/northwind-dental${path}`,
    { method, headers: { origin: hallkeep.address }, ...(data === undefined ? {} : { data }) },
  );
  expect(answer.ok(), `${method} ${path}: ${await answer.text()}`).toBe(true);
  return (answer.status() === 204 ? undefined : await answer.json()) as T;
}

/** Makes people members, as somebody who was invited would be, and gives the ids of their places. */
export async function addPeople(
  hallkeep: Hallkeep,
  people: { name: string; address: string }[],
): Promise<Map<string, string>> {
  const rows = people.map((one) => ({ ...one, person: crypto.randomUUID(), id: crypto.randomUUID() }));
  const db = hallkeep.database;
  await db`INSERT INTO people (id, name)
    SELECT * FROM unnest(${rows.map((one) => one.person)}::uuid[], ${rows.map((one) => one.name)}::text[])`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
    SELECT one.id, o.id, one.person, one.name, one.address, true FROM organizations o, unnest(
      ${rows.map((one) => one.id)}::uuid[], ${rows.map((one) => one.person)}::uuid[],
      ${rows.map((one) => one.name)}::text[], ${rows.map((one) => one.address)}::text[]
    ) AS one (id, person, name, address)`;
  return new Map(rows.map((one) => [one.name, one.id]));
}

const NAMES = ["Ana Duarte", "Jonas Weber", "Mina Okafor", "Priya Natarajan", "Sam Whitlock", "Tomas Lind"];

/** A small practice: six people beside the owner, three groups and four apps. */
export async function northwind(hallkeep: Hallkeep, page: Page) {
  await setUp(hallkeep, page);
  const people = await addPeople(
    hallkeep,
    NAMES.map((name) => ({
      name,
      address: `${name.toLowerCase().replace(" ", ".")}@example.com`,
    })),
  );
  const groups = new Map<string, string>();
  for (const [title, name] of [
    ["Everyone at the practice", "everyone"],
    ["Front desk", "front-desk"],
    ["Bookkeeping", "bookkeeping"],
  ] as const) {
    const { id } = await ask(page, hallkeep, "POST", "/groups", { name, title });
    groups.set(name, id);
  }
  const put = (group: string, person: string) =>
    ask(page, hallkeep, "POST", `/groups/${groups.get(group)}/members`, { person: people.get(person) });
  for (const name of NAMES) await put("everyone", name);
  for (const name of ["Ana Duarte", "Jonas Weber", "Sam Whitlock"]) await put("front-desk", name);
  await put("bookkeeping", "Priya Natarajan");
  const apps = new Map<string, string>();
  for (const [title, name] of [
    ["Grafana", "grafana"],
    ["Nextcloud", "nextcloud"],
    ["Patient recall", "patient-recall"],
    ["Wiki", "wiki"],
  ] as const) {
    const made = await ask<{ id?: string; app?: { id: string } }>(page, hallkeep, "POST", "/apps", {
      name,
      title,
      oidc: { redirect_addresses: [`https://${name}.example.com/callback`] },
    });
    apps.set(name, made.app?.id ?? made.id ?? "");
  }
  const give = (app: string, group: string) =>
    ask(page, hallkeep, "POST", "/access", { app: apps.get(app), group: groups.get(group) });
  await give("nextcloud", "everyone");
  await give("wiki", "everyone");
  await give("patient-recall", "front-desk");
  await ask(page, hallkeep, "POST", "/access", {
    app: apps.get("grafana"),
    person: people.get("Mina Okafor"),
  });
  return { people, groups, apps, home: `${hallkeep.address}/console/northwind-dental` };
}

/**
 * Holds what is on the screen to WCAG AA as axe reads it, and to not scrolling sideways. With
 * SHOTS=1 a picture of it is left in shots/.
 */
export async function held(page: Page, name: string, at: string, fullPage = false) {
  await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
  const { violations } = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    // React Aria hides the rest of the page while the line's list is open: nothing in it can be
    // reached until Tab closes the list.
    .disableRules(name.startsWith("line") ? ["aria-hidden-focus"] : [])
    .analyze();
  expect(violations, name).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over, name).toBe(0);
  if (process.env.SHOTS === undefined) return;
  await page.screenshot({ path: `shots/console-${name}-${at}.png`, fullPage });
}

type Looking = Awaited<ReturnType<typeof northwind>> & {
  page: Page;
  hallkeep: Hallkeep;
  /** Goes to an address under the organization's, does something there, and holds it to the rules. */
  look: (name: string, path: string, act?: () => Promise<unknown>) => Promise<void>;
};

/**
 * Looks at the pages of one area at both widths, light and dark: WCAG AA as axe reads it, and nothing
 * that scrolls sideways. With SHOTS=1 there are pictures in shots/ to look at.
 */
export function pictures(looks: (at: Looking) => Promise<void>) {
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      test(`every page at ${width} px in ${colorScheme}`, async ({ hallkeep, device: _, page }) => {
        const filled = await northwind(hallkeep, page);
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        page.on("dialog", (dialog) => dialog.accept());
        const look: Looking["look"] = async (name, path, act) => {
          await page.goto(filled.home + path, { waitUntil: "networkidle" });
          await act?.();
          await held(page, name, `${width}-${colorScheme}`);
        };
        await looks({ ...filled, page, hallkeep, look });
      });
    }
  }
}

/**
 * Waits until a button in a list takes a press, for a key: a click waits by itself. A list that has just changed says so
 * from the next frame on, and until then its buttons look as if they took one.
 */
export async function takesPress(button: Locator) {
  await button.evaluate(() => new Promise((then) => requestAnimationFrame(() => requestAnimationFrame(then))));
  await expect(button).toBeEnabled();
}

/**
 * Presses a button twice as a double click does, where the first press puts another one in its place. The second comes as
 * soon as that one stands there: looked for at each frame, since `expect` looks again after up to a whole second, and
 * by then it would be a press of its own. Without another one there this never ends.
 */
export async function pressedTwice(page: Page, button: Locator, dx: number, dy: number) {
  const box = await button.boundingBox();
  if (box === null) throw new Error("There is no button.");
  const at = [box.x + dx, box.y + dy] as const;
  const first = await button.elementHandle();
  await page.mouse.click(...at);
  await page.waitForFunction(
    ([first, x, y]) => {
      const there = document.elementFromPoint(x, y)?.closest("button") ?? null;
      return there !== null && there !== first;
    },
    [first, ...at] as const,
  );
  await page.mouse.click(...at);
  return at;
}

/**
 * Presses a button as soon as these words stand on the page, as the second press of a double click does where the first
 * one changed what is there. `expect` and then `click` can take longer than the button waits, and then it is a press of
 * its own.
 */
export async function pressedAsSoonAs(page: Page, says: string, button: string) {
  const at = await page.waitForFunction(
    ([says, button]) => {
      if (!document.body.innerText.includes(says)) return null;
      const there = [...document.querySelectorAll("button")].find((one) => one.innerText.trim() === button);
      if (there === undefined) return null;
      there.scrollIntoView({ block: "center", behavior: "instant" });
      const { x, y, width, height } = there.getBoundingClientRect();
      return [x + width / 2, y + height / 2] as const;
    },
    [says, button] as const,
  );
  const [x, y] = (await at.jsonValue()) as readonly [number, number];
  await page.mouse.click(x, y);
}

/** Holds back the answer to a POST of `of`, which is made all the same, until it is let come. The first `passed` go through. */
export async function heldBack(page: Page, of: RegExp, passed = 0) {
  let left = passed;
  let made = (_: Record<string, unknown>) => {};
  const answer = new Promise<Record<string, unknown>>((resolve) => {
    made = resolve;
  });
  let open = () => {};
  const until = new Promise<void>((resolve) => {
    open = resolve;
  });
  await page.route(of, async (route) => {
    if (route.request().method() !== "POST" || left-- > 0) return route.fallback();
    const response = await route.fetch();
    made(await response.json());
    await until;
    await route.fulfill({ response });
  });
  const letCome = async () => {
    const came = page.waitForResponse((one) => one.request().method() === "POST" && of.test(one.url()));
    open();
    await (await came).finished();
    await page.waitForTimeout(500);
  };
  return { answer, letCome };
}

/** The page is come back to until it says this. */
export const comesBackTo = (page: Page, said: Locator) =>
  expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(said).toBeVisible({ timeout: 300 });
  }).toPass();
