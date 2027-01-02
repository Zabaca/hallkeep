import type { Page } from "@playwright/test";
import { addPeople, ask, beside, listTitle, northwind, pictures, pressedTwice, title } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const lostAnswer = "Hallkeep did not answer, so this may have been";

test("someone is found among 5,000 people and put in a group", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  const many = Array.from({ length: 5000 }, (_none, at) => ({
    name: `Member Number${at}`,
    address: `n${at}@example.com`,
  }));
  await addPeople(hallkeep, many);
  await page.goto(`${home}/groups?open=group.${groups.get("bookkeeping")}`);
  await page.getByLabel("Put someone in").fill("number77");
  await expect(page.getByText("There are others.")).toBeVisible();
  await page.getByLabel("Put someone in").fill("number777");
  const found = page.getByRole("list", { name: "People who could be put in" });
  await expect(found.getByRole("listitem")).toHaveText([/Member Number777/]);
  await page.getByRole("button", { name: "Put in" }).click();
  await expect(page.getByText("2 people in it")).toBeVisible();
  await expect(page.getByText("Already in it")).toBeVisible();
});

test("that somebody was not put in stays told, with their name, until it is put away", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.route(/\/members$/, async (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    await route.fulfill({
      status: 409,
      contentType: "application/problem+json",
      body: JSON.stringify({
        code: "changed_meanwhile",
        title: "It changed meanwhile",
        detail: "Nothing was done.",
        fix: "Try again.",
      }),
    });
  });
  const find = page.getByLabel("Put someone in");
  await find.fill("mina");
  await page.getByRole("button", { name: "Put in" }).click();
  const told = beside(page).getByRole("alert").filter({ hasText: "Mina Okafor was not put in" });
  await expect(told).toContainText("It changed meanwhile");
  await find.fill("nobody at all");
  await expect(page.getByText("Nobody here is called that.")).toBeVisible();
  await expect(told).toBeVisible();
  await told.getByRole("button", { name: "Put away" }).click();
  await expect(told).toHaveCount(0);
  await expect(find).toBeFocused();
});

test("removing a group says what is lost, and asks", async ({ hallkeep, device: _, page }) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.getByRole("button", { name: "Take out" }).first().click();
  await expect(page.getByText("2 people in it")).toBeVisible();
  await page.getByRole("button", { name: "Remove this group" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("2 people are no longer in it: Jonas Weber and Sam Whitlock.");
  await expect(ask).toContainText("They can no longer open Patient recall");
  await ask.getByRole("button", { name: "Yes, remove Front desk" }).click();
  await expect(page).toHaveURL(`${home}/groups`);
  await expect(title(page)).toHaveText("2 groups");
});

test("whoever was taken out or put in is shown so when nothing can be read again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.getByLabel("Put someone in").fill("mina");
  await expect(page.getByRole("button", { name: "Put in" })).toBeVisible();
  await page.route("**/api/v1/**", (route) =>
    // Who is signed in is still answered: without that nothing would be sent.
      route.request().method() === "GET" && !route.request().url().endsWith("/api/v1/me")
        ? route.abort()
        : route.fallback(),
  );
  const members = page.getByRole("list", { name: "Who is in it" });
  await members
    .getByRole("listitem")
    .filter({ hasText: "Jonas Weber" })
    .getByRole("button", { name: "Take out" })
    .click();
  await expect(members).not.toContainText("Jonas Weber");
  await expect(page.getByText("could not be read again")).toBeVisible();
  await page.getByRole("button", { name: "Put in" }).click();
  await expect(members).toContainText("Mina Okafor");
  await expect(page.getByText("Already in it")).toBeVisible();

  await page.getByRole("button", { name: "Remove this group" }).click();
  await page.getByRole("button", { name: "Yes, remove Front desk" }).click();
  await expect(page).toHaveURL(`${home}/groups`);
  await expect(title(page)).toHaveText("2 groups");
});

test("a group whose answer was lost is added once, also after loading the page again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  page.on("dialog", (dialog) => dialog.accept());
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  await page.route("**/groups", async (route) => {
    await route.fetch();
    await route.abort();
  });
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(page.getByText(lostAnswer)).toBeVisible();
  await expect(page.getByText("It is not added twice.")).toBeVisible();
  await page.unroute("**/groups");
  await page.reload();
  await expect(page.getByLabel("What people call it")).toHaveValue("Night shift");
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Night shift");
  await expect(listTitle(page)).toHaveText("4 groups");
});

test("a group whose form was closed while it was being added is added once", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  let go = () => {};
  const held = new Promise<void>((resolve) => {
    go = resolve;
  });
  await page.route("**/groups", async (route) => {
    await held;
    await route.continue();
  });
  const answered = page.waitForResponse((one) => one.request().method() === "POST");
  await page.getByRole("button", { name: "Add the group" }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("What people call it")).toBeHidden();
  go();
  await answered;
  await expect(title(page)).toHaveText("4 groups");
  await page.getByRole("button", { name: "Add a group" }).click();
  await expect(page.getByLabel("What people call it")).toHaveValue("Night shift");
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Night shift");
  await expect(listTitle(page)).toHaveText("4 groups");
});

test("a group that was added, lost and removed meanwhile can be added again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  await page.route("**/groups", async (route) => {
    await route.fetch();
    await route.abort();
  });
  const add = page.getByRole("button", { name: "Add the group" });
  await add.click();
  await expect(page.getByText(lostAnswer)).toBeVisible();
  await page.unroute("**/groups");
  await ask(page, hallkeep, "DELETE", "/groups/night-shift");
  await add.click();
  await expect(page.getByText("Add it again to make a new one.")).toBeVisible();
  await add.click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Night shift");
});

test("a change whose answer was lost is looked up", async ({ hallkeep, device: _, page }) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("bookkeeping")}`);
  await page.route("**/members/*", async (route) => {
    await route.fetch();
    await route.abort();
  });
  await page.getByRole("button", { name: "Take out" }).click();
  await expect(page.getByText("Nobody is in it yet")).toBeVisible();
});

pictures(async ({ look, page, groups }) => {
  await look("home-beside", `?open=group.${groups.get("front-desk")}`);
  await look("groups", "/groups");
  await look("group", `/groups?open=group.${groups.get("front-desk")}`);
  await look("new-group", "/groups?open=new-group", async () => {
    await page.getByLabel("What people call it").fill("Front desk");
    await page.getByRole("button", { name: "Add the group" }).click();
    await expect(page.locator("[aria-invalid=true]").first()).toBeVisible();
  });
});

test("a group that is there already is named, with the way to it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await beside(page).getByRole("textbox", { name: "What people call it" }).fill("Front desk");
  await beside(page).getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page)).toContainText("There is a group called front-desk already.");
  await beside(page).getByRole("button", { name: /Front desk/ }).click();
  await expect(page).toHaveURL(new RegExp(`open=group\\.${groups.get("front-desk")}`));
});

test.describe("when a line goes, the next one comes to lie under the pointer", () => {
  test.use({ hasTouch: true, viewport: { width: 1280, height: 900 } });

  const people = (page: Page) => beside(page).getByRole("list", { name: "Who is in it" }).getByRole("listitem");
  const out = (page: Page) => people(page).getByRole("button", { name: /^Take / });
  /** The first line's button and where it lies. The next one lies there too once that line has gone. */
  const frontDesk = async (page: Page, at: string) => {
    await page.goto(at);
    await expect(people(page)).toHaveText([/Ana Duarte/, /Jonas Weber/, /Sam Whitlock/]);
    await expect(out(page).first()).toBeEnabled();
    await out(page).first().scrollIntoViewIfNeeded();
    const place = await out(page).first().boundingBox();
    if (place === null) throw new Error("nobody can be taken out");
    return [place.x + place.width / 2, place.y + place.height / 2] as const;
  };
  /** As `pressedTwice`, for a finger and a key: does `press`, and looks at each frame whether that line is gone. */
  const untilGone = async (page: Page, press: () => Promise<void>) => {
    const line = await people(page).first().elementHandle();
    await press();
    await page.waitForFunction((one) => one?.isConnected === false, line);
  };
  const presses = {
    "two clicks": async (page: Page) => {
      await pressedTwice(page, out(page).first(), 20, 15);
    },
    "two taps": async (page: Page, x: number, y: number) => {
      await untilGone(page, () => page.touchscreen.tap(x, y));
      await page.touchscreen.tap(x, y);
    },
    "a second press that is held until the buttons take one": async (page: Page, x: number, y: number) => {
      await untilGone(page, () => page.mouse.click(x, y));
      await page.mouse.down();
      await expect(out(page).first()).toBeEnabled();
      await page.mouse.up();
    },
    "Enter, and Enter again": async (page: Page) => {
      await out(page).first().focus();
      await untilGone(page, () => page.keyboard.press("Enter"));
      await page.keyboard.press("Enter");
      await expect(people(page).first()).toBeFocused();
      await expect(out(page).first()).toBeEnabled();
      await page.keyboard.press("Enter");
    },
  };
  for (const [what, press] of Object.entries(presses)) {
    test(`${what}: one is taken out and nobody else`, async ({ hallkeep, device: _, page }) => {
      const { home, groups } = await northwind(hallkeep, page);
      const [x, y] = await frontDesk(page, `${home}/groups?open=group.${groups.get("front-desk")}`);
      const asked: string[] = [];
      page.on("request", (request) => {
        if (request.method() === "DELETE") asked.push(request.url());
      });
      await press(page, x, y);
      // Long enough for a second one to be asked for: the list shows that only once it is done.
      await page.waitForTimeout(400);
      expect(asked).toHaveLength(1);
      await expect(people(page)).toHaveText([/Jonas Weber/, /Sam Whitlock/]);
    });
  }

  /** A long list of groups with one open beside it, and what is asked to be taken out. */
  const besideMany = async (hallkeep: Hallkeep, page: Page, width: number) => {
    const { home, groups } = await northwind(hallkeep, page);
    for (let at = 0; at < 25; at++) {
      await ask(page, hallkeep, "POST", "/groups", { name: `g-${at}`, title: `Group ${at}` });
    }
    await page.setViewportSize({ width, height: 600 });
    await frontDesk(page, `${home}/groups?open=group.${groups.get("front-desk")}`);
    const asked: string[] = [];
    page.on("request", (request) => {
      if (request.method() === "DELETE") asked.push(request.url());
    });
    return asked;
  };
  const scrolls = async (page: Page) => {
    await page.mouse.move(120, 300);
    await page.mouse.wheel(0, 200);
    await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(200);
    // Nothing in the list waits by now, whatever the scrolling did.
    await page.waitForTimeout(700);
  };
  for (const [what, width] of [["a click", 1000], ["Enter", 1280], ["a click", 1680]] as const) {
    test(`the first press after the page was scrolled counts, ${what} at ${width} px`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      const asked = await besideMany(hallkeep, page, width);
      const one = out(page).first();
      if (what === "Enter") await one.focus();
      const place = await one.boundingBox();
      await scrolls(page);
      expect((await one.boundingBox())?.y, "it sticks").toBeCloseTo(place?.y ?? 0, 0);
      if (what === "Enter") await page.keyboard.press("Enter");
      else await page.mouse.click((place?.x ?? 0) + 20, (place?.y ?? 0) + 15);
      await expect(people(page)).toHaveCount(2);
      expect(asked).toHaveLength(1);
    });
  }

  test("a line above the page that comes moves the lines beside a list too, and they wait", async ({
    hallkeep,
    device: _,
    page,
    context,
  }) => {
    const asked = await besideMany(hallkeep, page, 1280);
    const one = await out(page).first().elementHandle();
    const top = (await out(page).first().boundingBox())?.y ?? 0;
    await context.setOffline(true);
    await page.waitForFunction(([one, top]) => (one?.getBoundingClientRect().y ?? 0) > top + 20, [one, top] as const);
    const now = await out(page).first().boundingBox();
    await page.mouse.click((now?.x ?? 0) + 20, (now?.y ?? 0) + 15);
    await page.waitForTimeout(300);
    expect(asked).toHaveLength(0);
    await expect(out(page).first()).toBeEnabled();
    await context.setOffline(false);
    await expect(page.getByText("You are offline")).toHaveCount(0);
    await out(page).first().click();
    await expect(people(page)).toHaveCount(2);
    expect(asked).toHaveLength(1);
  });

  test("whoever takes out one after the other, a second for each, is not held up", async ({
    hallkeep,
    device: _,
    page,
  }) => {
    const { home, groups } = await northwind(hallkeep, page);
    const [x, y] = await frontDesk(page, `${home}/groups?open=group.${groups.get("front-desk")}`);
    for (const left of [2, 1, 0]) {
      await page.mouse.click(x, y);
      await expect(people(page)).toHaveCount(left);
      await page.waitForTimeout(800);
    }
  });
});
