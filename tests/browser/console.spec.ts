import type { Page, Route } from "@playwright/test";
import { addPeople, ask, beside, listTitle, northwind, pictures, title } from "./console.ts";
import { type Device, expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

/** Ends every session, as somebody does who signs out everywhere. */
const endSessions = (hallkeep: Hallkeep) =>
  hallkeep.database`UPDATE sessions SET revoked_at = now()`;

test("from an empty database to Home, a group and out again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.goto(hallkeep.address);
  await expect(title(page)).toHaveText("Hallkeep is not set up yet");
  await page.goto(await hallkeep.setupLink());
  await page.getByLabel("Your organization's name").fill("Northwind Dental");
  await page.getByLabel("Your name").fill("Robin Vega");
  await page.getByLabel("Your email address").fill("robin@example.com");
  await page.getByRole("button", { name: "Make your passkey" }).click();

  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  // What is theirs to do stands under the title, which says so.
  await expect(title(page)).toHaveText("Two things to do");
  await expect(page).toHaveTitle("Home · Northwind Dental");
  const log = await ask<{ items: object[] }>(page, hallkeep, "GET", "/audit-log");
  await expect(page.locator(".log li")).toHaveCount(log.items.length);

  await page.getByRole("link", { name: "Add a group" }).click();
  await expect(page).toHaveURL(/\/groups\?open=new-group$/);
  await page.getByLabel("What people call it").fill("Front desk");
  await expect(page.getByLabel("Short name")).toHaveValue("front-desk");
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Front desk");
  await expect(listTitle(page)).toHaveText("1 group");

  await page.getByRole("button", { name: "Robin Vega" }).click();
  await page.getByRole("menuitem", { name: "My apps, and signing out" }).click();
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.goto(`${hallkeep.address}/console`);
  await expect(page).toHaveURL(/\/sign-in\?request=/);
});

test("the first page is small, and comes with nothing from elsewhere", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Network.enable");
  await devtools.send("Network.setCacheDisabled", { cacheDisabled: true });
  const kinds = new Map<string, string>();
  const sizes = { page: 0, fonts: 0 };
  const hosts = new Set<string>();
  devtools.on("Network.responseReceived", ({ requestId, response, type }) => {
    kinds.set(requestId, type);
    hosts.add(new URL(response.url).origin);
  });
  devtools.on("Network.loadingFinished", ({ requestId, encodedDataLength }) => {
    sizes[kinds.get(requestId) === "Font" ? "fonts" : "page"] += encodedDataLength;
  });
  // The larger of the two ways it is compressed.
  await page.route("**/console/**", (route) =>
    route.continue({ headers: { ...route.request().headers(), "accept-encoding": "gzip" } }),
  );
  await page.goto(`${hallkeep.address}/console`, { waitUntil: "networkidle" });
  await expect(page.locator(".log li").first()).toBeVisible();
  console.log(`first load: ${sizes.page} bytes, and ${sizes.fonts} of typefaces`);
  expect(sizes.page).toBeGreaterThan(50_000);
  expect(sizes.page).toBeLessThan(200 * 1024);
  expect([...hosts]).toEqual([hallkeep.address]);
});

test("a session that ends while a form is filled in loses nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  await page.getByLabel("Short name").fill("nights");
  await endSessions(hallkeep);
  await page.getByRole("button", { name: "Add the group" }).click();

  const over = page.getByRole("alertdialog", { name: "You are no longer signed in" });
  await over.getByRole("button", { name: "Sign in" }).click();
  await expect(page).toHaveURL(/\/sign-in\?request=/);
  await page.getByRole("button", { name: "Use your passkey" }).click();

  await expect(page).toHaveURL(`${home}/groups?open=new-group`);
  await expect(page.getByLabel("What people call it")).toHaveValue("Night shift");
  await expect(page.getByLabel("Short name")).toHaveValue("nights");
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Night shift");
  await expect(listTitle(page)).toHaveText("4 groups");
  // What was added is not in the form for the next one.
  await page.getByRole("button", { name: "Add a group" }).click();
  await expect(page.getByLabel("What people call it")).toHaveValue("");
});

test("someone who signed in in another tab goes on without a form of their own being lost", async ({
  hallkeep,
  device: _,
  page,
  context,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  const cookies = await context.cookies();
  await context.clearCookies();
  await page.getByRole("button", { name: "Add the group" }).click();
  const over = page.getByRole("alertdialog");
  await expect(over).toBeVisible();
  await context.addCookies(cookies);
  await over.getByRole("button", { name: "Sign in" }).click();
  await expect(over).toBeHidden();
  await expect(page).toHaveURL(`${home}/groups?open=new-group`);
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Night shift");
});

test("the form of one person is never shown to the next in the same tab", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  // The same tab, and the same organization, with somebody else in it.
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) one.caller_id = crypto.randomUUID();
    await route.fulfill({ response: answer, json: me });
  });
  page.on("dialog", (dialog) => dialog.accept());
  await page.reload();
  await expect(page.getByLabel("What people call it")).toHaveValue("");
  const kept = await page.evaluate(() => JSON.stringify(sessionStorage));
  expect(kept).not.toContain("Night shift");
});

test.describe("two people change one app", () => {
  const field = (page: Page) => page.getByLabel("What people call it");
  const save = (page: Page) => page.getByRole("button", { name: "Save", exact: true });
  const both = (page: Page) => page.getByText("Someone changed this while you were at it");
  const tick = (page: Page) => page.getByRole("checkbox", { name: /Groups and roles/ });
  /** An app's settings are under Advanced, which is closed. */
  const advanced = (page: Page) => page.getByText("Advanced", { exact: true }).click();

  const opened = async (hallkeep: Hallkeep, page: Page, _device: Device) => {
    const { apps, home } = await northwind(hallkeep, page);
    const path = `/apps/${apps.get("wiki")}`;
    await page.goto(`${home}?open=app.${apps.get("wiki")}`);
    await advanced(page);
    const now = () =>
      ask<{ title: string; version: string; oidc: { groups_in_id_token: boolean } }>(
        page,
        hallkeep,
        "GET",
        path,
      );
    const other = (change: object) => ask(page, hallkeep, "PATCH", path, change);
    return { now, other };
  };

  test("each another field, and both stay", async ({ hallkeep, device, page }) => {
    const { now, other } = await opened(hallkeep, page, device);
    const sent: unknown[] = [];
    page.on("request", (one) => one.method() === "PATCH" && sent.push(one.postDataJSON()));
    await field(page).fill("Handbook");
    await other({ oidc: { groups_in_id_token: true } });
    await save(page).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    const app = await now();
    expect([app.title, app.oidc.groups_in_id_token]).toEqual(["Handbook", true]);
    await expect(tick(page)).toBeChecked();
    // Only what was changed was sent, both times.
    expect(sent).toEqual([{ title: "Handbook" }, { title: "Handbook" }]);
  });

  test("what is changed while the rest is being saved stays, and is not called saved", async ({
    hallkeep,
    device,
    page,
  }) => {
    const { now } = await opened(hallkeep, page, device);
    let go = () => {};
    const held = new Promise<void>((resolve) => {
      go = resolve;
    });
    await field(page).fill("Handbook");
    await page.route("**/audit-log?**", async (route) => {
      await held;
      await route.continue();
    });
    const answered = page.waitForResponse((one) => one.request().method() === "PATCH");
    await save(page).click();
    await answered;
    await tick(page).check();
    go();
    await expect(save(page)).toBeVisible();
    await expect(tick(page)).toBeChecked();
    await expect(page.getByText("Not saved yet")).toBeVisible();
    await expect(page.getByText("Saved", { exact: true })).toBeHidden();
    await save(page).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    const app = await now();
    expect([app.title, app.oidc.groups_in_id_token]).toEqual(["Handbook", true]);
  });

  test("trying again sends what Save was pressed for, and nothing ticked since", async ({
    hallkeep,
    device,
    page,
  }) => {
    const { now, other } = await opened(hallkeep, page, device);
    let go = () => {};
    const held = new Promise<void>((resolve) => {
      go = resolve;
    });
    const sent: unknown[] = [];
    await page.route("**/apps/*", async (route) => {
      if (route.request().method() === "PATCH") {
        sent.push(route.request().postDataJSON());
        await held;
      }
      await route.fallback();
    });
    await field(page).fill("Handbook");
    // Somebody else's change to another field makes the version an old one.
    await other({ enabled: false });
    await save(page).click();
    await expect.poll(() => sent.length).toBe(1);
    await tick(page).check();
    go();
    await expect.poll(() => sent.length).toBe(2);
    await expect(save(page)).toBeVisible();
    expect(sent).toEqual([{ title: "Handbook" }, { title: "Handbook" }]);
    await expect(tick(page)).toBeChecked();
    await expect(page.getByText("Not saved yet")).toBeVisible();
    await expect(page.getByText("Saved", { exact: true })).toBeHidden();
    const app = await now();
    expect([app.title, app.oidc.groups_in_id_token]).toEqual(["Handbook", false]);
  });

  test("what is changed before the answer to a save stays too", async ({
    hallkeep,
    device,
    page,
  }) => {
    const { now } = await opened(hallkeep, page, device);
    let go = () => {};
    const held = new Promise<void>((resolve) => {
      go = resolve;
    });
    await page.route("**/apps/*", async (route) => {
      if (route.request().method() === "PATCH") await held;
      await route.fallback();
    });
    await field(page).fill("Handbook");
    const sent = page.waitForRequest((one) => one.method() === "PATCH");
    await save(page).click();
    await sent;
    await field(page).fill("Handbook of the practice");
    await tick(page).check();
    go();
    await expect(page.getByText("Not saved yet")).toBeVisible();
    await expect(save(page)).toBeVisible();
    await expect(field(page)).toHaveValue("Handbook of the practice");
    await expect(both(page)).toBeHidden();
    expect((await now()).title).toBe("Handbook");
    await save(page).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    const app = await now();
    expect([app.title, app.oidc.groups_in_id_token]).toEqual(["Handbook of the practice", true]);
  });

  test("what was saved is shown when nothing can be read again, and that is said", async ({
    hallkeep,
    device,
    page,
  }) => {
    await opened(hallkeep, page, device);
    await expect(page.locator(".log li").first()).toBeVisible();
    await field(page).fill("Handbook");
    await page.route("**/api/v1/**", (route) =>
      // Who is signed in is still answered: without that nothing would be sent.
      route.request().method() === "GET" && !route.request().url().endsWith("/api/v1/me")
        ? route.abort()
        : route.fallback(),
    );
    await save(page).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    await expect(field(page)).toHaveValue("Handbook");
    await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Handbook");
    const outOfDate = page.getByText("could not be read again");
    await expect(outOfDate).toBeVisible();
    // Also for someone who has scrolled down, under the bar and not behind it.
    await page.setViewportSize({ width: 1440, height: 500 });
    await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
    expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(200);
    await expect(outOfDate).toBeInViewport({ ratio: 1 });
    const again = page.getByRole("button", { name: "Read it again" });
    await again.click({ trial: true });
    // Nor does it lie over what the keyboard goes back to.
    await page.setViewportSize({ width: 360, height: 400 });
    await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
    const line = await page.locator(".offline-banner").boundingBox();
    const under = (line?.y ?? 0) + (line?.height ?? 0);
    await save(page).focus();
    const last = page.getByLabel("Where it is told that someone signed out");
    const another = page.getByRole("button", { name: "Add another" }).last();
    for (const before of [last, another]) {
      await page.keyboard.press("Shift+Tab");
      await expect(before).toBeFocused();
      const top = () => before.evaluate((it) => it.getBoundingClientRect().top);
      await expect.poll(top).toBeGreaterThanOrEqual(under);
    }
    await page.unroute("**/api/v1/**");
    await page.getByRole("button", { name: "Read it again" }).click();
    await expect(page.getByText("could not be read again")).toBeHidden();
    await expect(field(page)).toHaveValue("Handbook");
  });

  test("the same field, and both are shown before either is lost", async ({
    hallkeep,
    device,
    page,
  }) => {
    const { now, other } = await opened(hallkeep, page, device);
    await field(page).fill("Handbook");
    await other({ title: "Knowledge base" });
    await save(page).click();
    await expect(both(page)).toBeVisible();
    await expect(page.locator(".meanwhile")).toContainText("Knowledge base");
    expect((await now()).title).toBe("Knowledge base");

    // Saving without a choice sends nothing.
    await save(page).click();
    await expect(page.locator(".meanwhile")).toBeFocused();
    expect((await now()).title).toBe("Knowledge base");

    await page.getByRole("button", { name: "Keep mine" }).click();
    await expect(both(page)).toBeHidden();
    await save(page).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    expect((await now()).title).toBe("Handbook");

    await field(page).fill("Mine again");
    await other({ title: "Theirs again" });
    await save(page).click();
    await page.getByRole("button", { name: "Use theirs" }).click();
    await expect(field(page)).toHaveValue("Theirs again");
    expect((await now()).title).toBe("Theirs again");
  });

  test("a mistake is shown at its field with the way to fix it", async ({
    hallkeep,
    device,
    page,
  }) => {
    await opened(hallkeep, page, device);
    await field(page).fill(" ");
    await save(page).click();
    await expect(field(page)).toHaveAttribute("aria-invalid", "true");
    await expect(field(page)).toBeFocused();
    await expect(field(page)).toHaveAccessibleDescription(/\S/);
    await page.getByRole("button", { name: "Put it back as it was" }).click();
    await expect(field(page)).toHaveValue("Wiki");
  });

  test("a setting that this page does not know is named, and never sent", async ({
    hallkeep,
    device,
    page,
  }) => {
    await opened(hallkeep, page, device);
    await page.route("**/apps/*", async (route) => {
      if (route.request().method() !== "GET") return route.fallback();
      const answer = await route.fetch();
      const app = await answer.json();
      app.oidc.later = "x";
      await route.fulfill({ response: answer, json: app });
    });
    await page.reload();
    await advanced(page);
    await expect(page.getByText("One more setting is set that has no place here")).toContainText(
      "oidc.later",
    );
    const sent = page.waitForRequest((one) => one.method() === "PATCH");
    await tick(page).check();
    await save(page).click();
    expect((await sent).postDataJSON()).toEqual({ oidc: { groups_in_id_token: true } });
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    // It is read once more after that, which is not to be under way when Hallkeep stops.
    await page.unrouteAll({ behavior: "wait" });
  });
});

test("the line finds anyone among 5,000 people, and what can be done", async ({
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
  await page.goto(home);
  await expect(page.locator(".log li").first()).toBeVisible();
  await page.keyboard.press("/");
  const line = page.getByRole("combobox");
  await expect(line).toBeFocused();
  const begun = Date.now();
  await line.pressSequentially("number4321");
  await expect(page.getByRole("option", { name: /Member Number4321/ })).toBeVisible();
  console.log(`found among 5,000 in ${Date.now() - begun} ms, typing included`);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Member Number4321");

  // From a page that is there, it opens beside that page.
  await page.goto(`${home}/groups`);
  await line.fill("front");
  await page.getByRole("option", { name: /Front desk/ }).click();
  await expect(page).toHaveURL(`${home}/groups?open=group.${groups.get("front-desk")}`);

  await line.fill("new gr");
  await page.getByRole("option", { name: "Add a group" }).click();
  await expect(page.getByLabel("What people call it")).toBeVisible();
  await line.fill("zzzz");
  await expect(page.getByText("Nothing here is called that")).toBeVisible();
  // A question is no name. What it names that is there is offered in the log, and nothing else is.
  await line.fill("who let Ana into Grafana");
  const log = page.getByRole("option", { name: /Ana Duarte|Grafana/ });
  await expect(log).toHaveText([
    "What happened about Ana Duarte and Grafana",
    "What Ana Duarte did about Grafana",
    "What happened about Ana Duarte",
    "What happened about Grafana",
  ]);
  await line.fill("who let qqq into zzz");
  await expect(page.getByText("Nothing here is called that")).toBeVisible();
  await line.fill("who let Ana into Grafana");
  await page.getByRole("option", { name: "What happened about Ana Duarte and Grafana" }).click();
  await expect(page).toHaveURL(/\/audit-log\?about=person\.[0-9a-f-]+&about=app\.[0-9a-f-]+$/);
});

test("a refused sign-in is found by the number that was shown", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await northwind(hallkeep, page);
  await hallkeep.database`
    INSERT INTO audit_log (id, organization_id, kind, actor, reference, details)
    SELECT gen_random_uuid(), organization_id, 'app_refused', actor, '7KQ2-M4XD',
      jsonb_build_object('kind', 'app_refused', 'app', details -> 'app', 'reason', 'no_access')
    FROM audit_log WHERE kind = 'app_added' LIMIT 1`;
  await page.goto(`${hallkeep.address}/console`);
  await page.getByRole("combobox").fill("7kq2m4xd");
  await page.getByRole("option", { name: /was not let in to/ }).click();
  await expect(beside(page).getByText(/was not let in to/)).toBeVisible();
});

test("what a person may not do is not offered, and says so when asked for", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await hallkeep.database`
    INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m, roles r
    WHERE m.name = 'Ana Duarte' AND r.key = 'owner'`;
  await hallkeep.database`
    UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = 'auditor')
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;
  await page.goto(home);
  await expect(page.locator(".log li").first()).toBeVisible();
  await expect(page.getByRole("link", { name: "Add a group" })).toBeHidden();
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await expect(page.getByText("3 people in it")).toBeVisible();
  await expect(page.getByRole("button", { name: /Take out|Remove this group/ })).toHaveCount(0);
  await page.goto(`${home}/groups?open=new-group`);
  await expect(beside(page).getByRole("link", { name: "Go to my apps" })).toBeVisible();

  await hallkeep.database`
    DELETE FROM membership_roles
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;
  await page.goto(home);
  await page.getByRole("main").getByRole("link", { name: "Go to my apps" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/apps`);
});

test("someone else who signed in meanwhile gets pages of their own", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    const [one] = me.organizations;
    Object.assign(one, { caller_id: people.get("Ana Duarte"), caller_name: "Ana Duarte" });
    await route.fulfill({ response: answer, json: me });
  });
  // As when they come back to the tab.
  const said = page.getByRole("alertdialog");
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(said).toBeVisible({ timeout: 300 });
  }).toPass();
  await said.getByRole("button", { name: "Go on as Ana Duarte" }).click();
  await expect(page.getByRole("button", { name: "Ana Duarte" })).toBeVisible();
  await expect(page.getByLabel("What people call it")).toHaveValue("");
  expect(await page.evaluate(() => JSON.stringify(sessionStorage))).not.toContain("Night shift");
});

test("an organization that asks for more offers another sign-in, and keeps what was typed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=new-group`);
  await page.getByLabel("What people call it").fill("Night shift");
  await hallkeep.database`UPDATE organizations SET rules = '{"methods": ["password"]}'`;
  page.on("dialog", (dialog) => dialog.accept());
  await page.reload();
  await expect(title(page)).toHaveText("Northwind Dental asks for more before you can go in");
  await page.getByRole("button", { name: "Sign in another way" }).click();
  await expect(page).toHaveURL(/\/sign-in\?request=/);
  await hallkeep.database`UPDATE organizations SET rules = '{}'`;
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${home}/groups?open=new-group`);
  await expect(page.getByLabel("What people call it")).toHaveValue("Night shift");
});

test("while it is not known who is signed in, that is shown", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  let go = () => {};
  const held = new Promise<void>((resolve) => {
    go = resolve;
  });
  await page.route("**/api/v1/me", async (route) => {
    await held;
    await route.continue();
  });
  await page.goto(home);
  await expect(page.locator(".skeleton-row").first()).toBeVisible();
  // Said to a screen reader once it has taken a moment, in a region that was there before the words.
  await expect(page.getByRole("log")).toHaveText("Loading the console");
  go();
  await expect(page.locator(".log li").first()).toBeVisible();
});

test("the list under the line stays while the page under it moves", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  for (const [width, height] of [
    [1440, 700],
    [390, 640],
  ] as const) {
    await page.setViewportSize({ width, height });
    // Home is still filling while somebody types.
    let letGo = () => {};
    const held = new Promise<void>((done) => {
      letGo = done;
    });
    const lists = /\/api\/v1\/.*\/(audit-log\?limit=|access-requests\?)/;
    await page.route(lists, async (route) => {
      await held;
      await route.fallback();
    });
    await page.goto(home);
    const line = page.getByRole("combobox");
    await line.fill("grafana");
    const option = page.getByRole("option", { name: /^Grafana/ });
    await expect(option).toBeVisible();
    letGo();
    await expect(page.locator(".log li").first()).toBeAttached();
    await expect(option).toBeVisible();

    /** How far the list is from the field, at whichever side of it it opened. */
    const apart = () =>
      page.evaluate(() => {
        const field = document.querySelector(".find-box")?.getBoundingClientRect();
        const list = document.querySelector(".found")?.getBoundingClientRect();
        if (field === undefined || list === undefined) return "no list";
        return Math.round(Math.max(list.top - field.bottom, field.top - list.bottom));
      });
    for (const scrolled of [120, 40]) {
      await page.evaluate((to) => window.scrollTo(0, to), scrolled);
      await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(scrolled);
      // The list closed here: the page had moved, and nothing opened it again.
      await expect(option).toBeVisible();
      await expect.poll(apart, `beside the field, ${width} wide`).toBe(6);
    }
    // Who closes it has closed it: the page moving does not bring it back.
    await page.keyboard.press("Escape");
    await expect(option).toHaveCount(0);
    await page.evaluate(() => window.scrollTo(0, 80));
    await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(80);
    await expect(option).toHaveCount(0);
    await line.fill("grafan");
    await expect(option).toBeVisible();
    // Elsewhere is the edge of the page, which no list reaches.
    await page.mouse.click(3, height / 3);
    await expect(option).toHaveCount(0);
    await page.evaluate(() => window.scrollTo(0, 120));
    await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(120);
    await expect(option).toHaveCount(0);
    await page.unroute(lists);
  }
});

test("the line shows what it found when a part of it failed, and says which", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(home);
  await page.route("**/apps?search=**", (route) => route.abort());
  await page.getByRole("combobox").fill("an");
  await expect(page.getByRole("option", { name: /Ana Duarte/ })).toBeVisible();
  await expect(page.getByText(/Not looked through.*: Apps\./)).toBeVisible();
  await page.getByRole("combobox").fill("wiki");
  await expect(page.getByText("Nothing in the others is called that.")).toBeVisible();
});

test("a page that fits its window does not scroll", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  for (const path of ["groups", "apps", "people"]) {
    await page.goto(`${home}/${path}`);
    await expect(page.locator(".leaf-list li").first()).toBeVisible();
    const over = () =>
      page.evaluate(
        () => document.documentElement.scrollHeight - document.documentElement.clientHeight,
      );
    expect(await over(), path).toBe(0);
  }
});

test("names of 200 letters without a space fit on a phone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.setViewportSize({ width: 360, height: 780 });
  const { home, groups, apps } = await northwind(hallkeep, page);
  const long = "W".repeat(200);
  const app = apps.get("wiki");
  await ask(page, hallkeep, "PATCH", `/apps/${app}`, { title: long });
  const group = groups.get("front-desk");
  const db = hallkeep.database;
  await db`UPDATE organizations SET title = ${long}`;
  await db`UPDATE memberships SET name = ${long} WHERE name IN ('Ana Duarte', 'Robin Vega')`;
  await db`UPDATE groups SET title = ${long} WHERE id = ${group ?? ""}`;
  await ask(page, hallkeep, "POST", "/access", { app, group });
  const fits = async (what: string) => {
    const over = await page.evaluate(() => {
      const wide = document.documentElement.clientWidth;
      const out = [...document.querySelectorAll("#main *, [role=alertdialog] *, .popover *")];
      return [
        document.documentElement.scrollWidth - wide,
        ...out.filter((one) => one.getBoundingClientRect().right > wide + 1).map((one) => one.outerHTML),
      ];
    });
    expect(over, what).toEqual([0]);
  };
  for (const path of ["", "/groups", `?open=app.${app}`, `/groups?open=group.${group}`]) {
    await page.goto(home + path, { waitUntil: "networkidle" });
    await fits(path);
  }
  await page.getByRole("button", { name: "Remove this group" }).click();
  const dialog = page.getByRole("alertdialog");
  await dialog.waitFor();
  await fits("the dialog");
  for (const button of await dialog.getByRole("button").all()) {
    await button.scrollIntoViewIfNeeded();
    await expect(button).toBeInViewport({ ratio: 0.99 });
  }
  await page.keyboard.press("Escape");
  await page.getByRole("combobox").fill("WWW");
  await page.getByRole("option").first().waitFor();
  await fits("the line");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(home, { waitUntil: "networkidle" });
  await fits("Home, wide");
});

test("the way between organizations is there only for two", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await northwind(hallkeep, page);
  await page.goto(`${hallkeep.address}/console`);
  await page.getByRole("button", { name: "Robin Vega" }).click();
  await expect(page.getByRole("menuitem")).toHaveCount(1);
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    const [one] = me.organizations;
    me.organizations.push({ ...one, id: crypto.randomUUID(), name: "lab", title: "Riverside Lab" });
    await route.fulfill({ response: answer, json: me });
  });
  await page.reload();
  await page.getByRole("button", { name: "Robin Vega" }).click();
  await page.getByRole("menuitem", { name: "Riverside Lab" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/lab`);
  await expect(page.getByRole("link", { name: "Hallkeep, Riverside Lab: home" })).toBeVisible();
});

/** Groups stands under More, among the places that are wanted less often. */
const toGroups = async (page: Page) => {
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Groups" }).click();
};

test("a server that is away, and one that was updated", async ({
  hallkeep,
  device: _,
  page,
  complaints,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(home);
  await expect(page.locator(".log li").first()).toBeVisible();
  await page.route("**/api/v1/**/groups?**", (route) => route.abort());
  await toGroups(page);
  await expect(page.getByRole("alert")).toBeVisible();
  await page.unroute("**/api/v1/**/groups?**");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(title(page)).toHaveText("3 groups");

  // The part it asks for is gone: the page is loaded again, once, and then says so.
  await page.route("**/_assets/AddGroup*", (route) => route.fulfill({ status: 404 }));
  await page.getByRole("button", { name: "Add a group" }).click();
  await expect(page.getByText("A part of the console did not arrive")).toBeVisible();
  expect(complaints.splice(0).join()).toContain("A part of the console did not arrive");
  await page.unroute("**/_assets/AddGroup*");
  await page.getByRole("button", { name: "Load the page again" }).click();
  await expect(page.getByLabel("What people call it")).toBeVisible();
});

// Firefox and Safari drop what is loading as soon as somebody goes elsewhere, and Chromium when the
// network changes just then.
test("whoever leaves while a screen loads gets where they were going", async ({
  hallkeep,
  device: _,
  page,
  complaints,
}) => {
  await setUp(hallkeep, page);
  await page.clock.install();
  const part = "**/_assets/Groups-*.js";
  const apps = `${hallkeep.address}/apps`;
  const held = new Map<string, Route>();
  for (const what of [part, apps]) await page.route(what, (route) => void held.set(what, route));
  const isHeld = (what: string) => expect.poll(() => held.has(what)).toBe(true);
  const leaves = async () => {
    await page.getByRole("button", { name: "Robin Vega" }).click();
    // It waits for the page that it leads to.
    await page.getByRole("menuitem", { name: "My apps, and signing out" }).click();
  };
  const loads: string[] = [];
  const loses = async () => {
    const lost = page.waitForEvent("requestfailed", (one) => one.url().includes("/_assets/Groups-"));
    await held.get(part)?.abort();
    await lost;
  };

  await page.goto(`${hallkeep.address}/console`);
  page.on("request", (one) => {
    if (one.isNavigationRequest()) loads.push(new URL(one.url()).pathname);
  });
  await toGroups(page);
  await isHeld(part);
  const left = leaves();
  await isHeld(apps);
  await loses();
  // Nothing comes of it, so they stay, are told, and can go on.
  await held.get(apps)?.fulfill({ status: 204 });
  await left;
  await page.clock.runFor(15_000);
  await expect(page.getByRole("button", { name: "Load the page again" })).toBeVisible();
  expect(complaints.splice(0).join()).toContain("A part of the console did not arrive");
  expect(loads).toEqual(["/apps"]);

  await page.unroute(apps);
  await page.getByRole("button", { name: "Robin Vega" }).click();
  await page.getByRole("menuitem", { name: "My apps, and signing out" }).click();
  await expect(page).toHaveURL(apps);
});

test("going back and forth with the browser, and with the keyboard", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(home);
  await toGroups(page);
  await expect(page.locator("#main")).toBeFocused();
  const row = page.getByRole("button", { name: /Front desk/ });
  await row.focus();
  await page.keyboard.press("Enter");
  await expect(beside(page)).toBeFocused();
  await expect(page).toHaveURL(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.keyboard.press("Escape");
  await expect(beside(page)).toBeHidden();
  await expect(row).toBeFocused();
  await page.goBack();
  await expect(page).toHaveURL(home);
  await expect(page.getByText("What happened")).toBeVisible();
});

pictures(async ({ look, page }) => {
  await look("home", "");
  await look("line", "", async () => {
    await page.getByRole("combobox").fill("an");
    await page.getByRole("option", { name: /Ana Duarte/ }).waitFor();
  });
  await look("line-empty", "", () => page.getByRole("combobox").click());
  await look("nothing", "/none");
  await look("out-of-date", "", async () => {
    await page.route("**/audit-log?**", (route) => route.abort());
    await page.evaluate(() => {
      const now = Date.now();
      Date.now = () => now + 10_000;
      window.dispatchEvent(new Event("focus"));
    });
    await page.getByRole("button", { name: "Read it again" }).waitFor();
    await page.unroute("**/audit-log?**");
  });
  await look("session-over", "/groups?open=new-group", async () => {
    await page.context().clearCookies();
    await page.getByLabel("What people call it").fill("Night shift");
    await page.getByRole("button", { name: "Add the group" }).click();
    await page.getByRole("alertdialog").waitFor();
  });
});

test("while the line still looks, nothing is said of how much there is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // All that a screen reader is told of the list, as it is told.
  await page.addInitScript(() => {
    const told: string[] = [];
    Object.assign(window, { told });
    new MutationObserver((changes) => {
      for (const one of changes.flatMap((change) => [...change.addedNodes])) {
        const text = one.textContent ?? "";
        if (/options? available/.test(text)) told.push(text);
      }
    }).observe(document, { childList: true, subtree: true });
  });
  await page.route("**/api/v1/organizations/*/apps?*", async (route) => {
    await new Promise((done) => setTimeout(done, 1_000));
    await route.continue();
  });
  await page.goto(home);
  const line = page.getByRole("combobox", { name: "Find something, or say what you want done" });
  await line.focus();
  await page.keyboard.type("wiki");
  await expect(page.getByRole("option", { name: /Wiki/ }).first()).toBeVisible();
  const told = () => page.evaluate(() => (window as unknown as { told: string[] }).told);
  await expect.poll(told).not.toEqual([]);
  expect((await told()).filter((one) => one.startsWith("0 "))).toEqual([]);
});
