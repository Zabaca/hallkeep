import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { addPeople, ask, northwind } from "./console.ts";
import { type Device, expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

const title = (page: Page) => page.getByRole("heading", { level: 1 });
const beside = (page: Page) => page.locator("section.leaf-thing");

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
  await expect(title(page)).toHaveText(/^\w+ things? happened today$/);
  await expect(page).toHaveTitle("Home · Northwind Dental");
  const log = await ask<{ items: object[] }>(page, hallkeep, "GET", "/audit-log");
  await expect(page.locator(".log li")).toHaveCount(log.items.length);

  await page.getByRole("link", { name: "Add a group" }).click();
  await expect(page).toHaveURL(/\/groups\?open=new-group$/);
  await page.getByLabel("What people call it").fill("Front desk");
  await expect(page.getByLabel("Short name")).toHaveValue("front-desk");
  await page.getByRole("button", { name: "Add the group" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Front desk");
  await expect(title(page).first()).toHaveText("1 group");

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
  await expect(title(page).first()).toHaveText("4 groups");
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

  const opened = async (hallkeep: Hallkeep, page: Page, _device: Device) => {
    const { apps, home } = await northwind(hallkeep, page);
    const path = `/apps/${apps.get("wiki")}`;
    await page.goto(`${home}?open=app.${apps.get("wiki")}`);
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
    await expect(page.getByText("One more setting is set that has no place here")).toContainText(
      "oidc.later",
    );
    const sent = page.waitForRequest((one) => one.method() === "PATCH");
    await tick(page).check();
    await save(page).click();
    expect((await sent).postDataJSON()).toEqual({ oidc: { groups_in_id_token: true } });
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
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

  // A person is put in a group by the same search.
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

test("removing a group says what is lost, and asks", async ({ hallkeep, device: _, page }) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.getByRole("button", { name: "Take out" }).first().click();
  await expect(page.getByText("2 people in it")).toBeVisible();
  await page.getByRole("button", { name: "Remove this group" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("2 people are no longer in it.");
  await expect(ask).toContainText("They can no longer open Patient recall");
  await ask.getByRole("button", { name: "Yes, remove Front desk" }).click();
  await expect(page).toHaveURL(`${home}/groups`);
  await expect(title(page)).toHaveText("2 groups");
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
  await page.getByRole("link", { name: "Groups", exact: true }).click();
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

test("going back and forth with the browser, and with the keyboard", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  await page.goto(home);
  await page.getByRole("link", { name: "Groups", exact: true }).click();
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

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`every page of the console at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      const { home, apps, groups, people } = await northwind(hallkeep, page);
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const look = async (name: string, path: string, act?: () => Promise<unknown>) => {
        await page.goto(home + path, { waitUntil: "networkidle" });
        await act?.();
        await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
        const { violations } = await new AxeBuilder({ page })
          .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
          // React Aria hides the rest of the page while the line's list is open: nothing in it can
          // be reached until Tab closes the list.
          .disableRules(name.startsWith("line") ? ["aria-hidden-focus"] : [])
          .analyze();
        expect(violations, name).toEqual([]);
        const over = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(over, name).toBe(0);
        if (process.env.SHOTS === undefined) return;
        await page.screenshot({ path: `shots/console-${name}-${width}-${colorScheme}.png` });
      };
      await look("home", "");
      await look("home-beside", `?open=group.${groups.get("front-desk")}`);
      await look("groups", "/groups");
      await look("group", `/groups?open=group.${groups.get("front-desk")}`);
      await look("new-group", "/groups?open=new-group", async () => {
        await page.getByLabel("What people call it").fill("Front desk");
        await page.getByRole("button", { name: "Add the group" }).click();
        await expect(page.locator("[aria-invalid=true]").first()).toBeVisible();
      });
      page.on("dialog", (dialog) => dialog.accept());
      await look("person", `?open=person.${people.get("Ana Duarte")}`);
      await look("app", `?open=app.${apps.get("wiki")}`, async () => {
        await page.getByLabel("What people call it").fill("Handbook");
        await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Knowledge" });
        await page.getByRole("button", { name: "Save", exact: true }).click();
        await expect(page.getByText("Use theirs")).toBeVisible();
      });
      await look("line", "", async () => {
        await page.getByRole("combobox").fill("an");
        await page.getByRole("option", { name: /Ana Duarte/ }).waitFor();
      });
      await look("line-empty", "", () => page.getByRole("combobox").click());
      await look("nothing", "/none");
      await look("session-over", "/groups?open=new-group", async () => {
        await page.context().clearCookies();
        await page.getByLabel("What people call it").fill("Night shift");
        await page.getByRole("button", { name: "Add the group" }).click();
        await page.getByRole("alertdialog").waitFor();
      });
    });
  }
}
