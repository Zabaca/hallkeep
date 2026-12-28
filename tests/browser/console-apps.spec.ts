import { writeFile } from "node:fs/promises";
import type { Page } from "@playwright/test";
import { App } from "./app.ts";
import { ask, beside, held, northwind, pictures } from "./console.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

interface Made {
  id: string;
  version: number;
  enabled: boolean;
  grants: number;
  launch_address: string | null;
  settings: { issuer: string; client_id: string; client_secret: string };
  oidc: {
    redirect_addresses: string[];
    public: boolean;
  };
}

test.use({ permissions: ["clipboard-read", "clipboard-write"] });

/** What a press of its Copy button puts on the clipboard. */
async function copy(page: Page, what: string): Promise<string> {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
}

/** Opens what the link says in its new tab, and gives that tab. */
async function open(page: Page, link: RegExp): Promise<Page> {
  const [tab] = await Promise.all([
    page.context().waitForEvent("page"),
    page.getByRole("link", { name: link }).click(),
  ]);
  return tab;
}

/** Adds an app as somebody would who has its address and nothing else. */
async function add(page: Page, name: string, address: string) {
  const none = page.getByLabel("No, it has none");
  if (!(await none.isChecked())) await page.getByLabel("Yes", { exact: true }).check();
  await page.getByLabel("What is it called?").fill(name);
  await page.getByLabel("Its address").fill(address);
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(name);
}

const offered = (page: Page, name: string) =>
  page
    .getByRole("list", { name: "People and groups who could be let in" })
    .getByRole("listitem")
    .filter({ hasText: name })
    .getByRole("button", { name: "Let in" });

/** Holds back the answer to what is sent there, until what comes back is called. */
async function holdBack(page: Page, url: RegExp, method: string): Promise<() => void> {
  let go = () => {};
  const gate = new Promise<void>((resolve) => (go = resolve));
  await page.route(url, async (route) => {
    if (route.request().method() === method) await gate;
    await route.fallback();
  });
  return go;
}

/**
 * The first five minutes: add, copy, try, mend the address that was not known, try again. `see`
 * looks at each stage.
 */
async function walk(
  hallkeep: Hallkeep,
  page: Page,
  see: (name: string) => Promise<unknown> = async () => {},
) {
  const app = await App.listen("/login/generic_oauth");
  await page.goto(`${hallkeep.address}/console/northwind-dental`);
  await page.getByRole("link", { name: "Add an app" }).click();
  await page.getByRole("button", { name: /Any app with OpenID Connect/ }).click();
  await page.getByLabel("What is it called?").fill("Metrics");
  await page.getByLabel("Its address").fill(app.address);
  await see("add");
  await page.getByLabel("Yes", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();

  await expect(beside(page).getByText("Metrics is added. Now connect it.")).toBeVisible();
  // One thing in the accent at a time: the secret first.
  const trying = page.getByRole("link", { name: "Open Metrics and sign in" });
  await expect(trying).toHaveClass(/button-main/);
  await see("added");
  const client_id = await copy(page, "Client ID");
  const client_secret = await copy(page, "client secret");
  const issuer = await copy(page, "Issuer address");
  expect(issuer).toBe(hallkeep.address);
  app.use({ issuer, client_id, client_secret });
  await page.getByRole("button", { name: "I have saved it" }).click();
  await expect(trying).toHaveClass(/button-go/);
  // By the keyboard alone, what comes next is under the hand.
  await expect(trying).toBeFocused();
  await expect(page.getByText("Saved, not shown again")).toBeVisible();

  // The app sends people back to a path that nobody has told Hallkeep of.
  const first = await open(page, /^Open Metrics/);
  await expect(first.getByRole("heading", { level: 1 })).toBeVisible();
  await first.close();
  await expect(page.getByText("Metrics wants people sent back to")).toContainText(
    "/login/generic_oauth",
  );
  // It is the next question, and nothing on it says that something failed.
  await expect(page.getByText("did not get in")).toHaveCount(0);
  await see("wrong-address");
  await page.getByRole("button", { name: "Allow it" }).click();
  await expect(page.getByText("Done. Now open Metrics again.")).toBeVisible();
  await expect(page.getByRole("link", { name: /^Open Metrics again/ })).toBeFocused();
  await expect(page.getByText("People are now sent back to")).toContainText("/login/generic_oauth");
  await see("allowed");

  const second = await open(page, /^Open Metrics/);
  await expect(second.getByText("Hello Robin Vega")).toBeVisible();
  await second.close();
  await expect(page.getByText("You signed in to Metrics just now.")).toBeVisible();
  await expect(page.getByText("It works.")).toHaveCount(1);
  // The press added, and took nothing away.
  const addresses = async () =>
    (await ask<Made>(page, hallkeep, "GET", "/apps/metrics")).oidc.redirect_addresses.sort();
  expect(await addresses()).toEqual([app.address, `${app.address}/login/generic_oauth`]);
  // Nothing more is offered: what was typed stays, and Advanced takes it out.
  await expect(page.getByRole("button", { name: /Remove/ })).toBeHidden();
  await see("works");
  // The connection is one line until somebody wants it.
  await expect(page.locator("details.connection")).not.toHaveAttribute("open");
  return app;
}

test("an app is added, its values copied, tried, its address mended, and others let in", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await walk(hallkeep, page);
  await offered(page, "Front desk").click();
  const who = page.getByRole("list", { name: "Who can use it", exact: true });
  await expect(who.getByRole("listitem")).toHaveCount(2);
  await expect(page.getByText("4 people", { exact: true })).toBeVisible();
  // It is the access that is taken, and a screen reader hears from whom.
  await expect(
    page.getByRole("button", { name: "Take access away from Front desk" }),
  ).toHaveText("Take access away");
  await page.getByText("See all 4 people").click();
  const everyone = page.getByRole("list", { name: "Everyone who can use it" });
  await expect(everyone.getByRole("listitem").filter({ hasText: "Jonas Weber" })).toContainText(
    "through Front desk",
  );
  // Loaded again, it says at its top that it works and who last got in.
  await page.reload();
  await expect(page.getByText("Last sign-in: you, today at")).toBeVisible();
  await expect(page.getByText(/^Connection: added on /)).toBeVisible();
  await page.goto(`${home}/apps`);
  // A row says something only when something is wrong.
  await expect(page.getByRole("button", { name: /Metrics/ })).toHaveText("App Metrics");
  app.stop();
});

test("the walk fits a phone and a desk, light and dark", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const app = await walk(hallkeep, page, async (name) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        // Under the bar a button counts as hidden, which it is not when somebody goes to it.
        await page.evaluate(() => window.scrollTo(0, 0));
        await held(page, `walk-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  });
  app.stop();
});

test("an app is added with three things, and nobody need know what a redirect is", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  await expect(page.getByRole("button", { name: "Cancel" })).toBeVisible();
  await expect(page.locator("details.advanced")).toHaveCount(0);
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByText("Say what the app is called.")).toBeVisible();
  await expect(page.getByText("value_missing")).toHaveCount(0);
  await page.getByLabel("What is it called?").fill("Wiki");
  await page.getByLabel("Its address").fill("wiki.example.com");
  await page.getByRole("button", { name: "Add the app" }).click();
  const unsaid = page.getByRole("group", { name: "Does it have a setting for single sign-on" });
  await expect(unsaid).toContainText("Say whether it has a setting for single sign-on.");
  await expect(page.getByLabel("Yes", { exact: true })).toBeFocused();
  await page.getByLabel("I am not sure").check();
  await expect(page.getByText("Add it all the same")).toBeVisible();
  await page.getByLabel("Yes", { exact: true }).check();
  await add(page, "Wiki", "wiki.example.com");
  const app = await ask<Made>(page, hallkeep, "GET", "/apps/wiki");
  expect(app).toMatchObject({
    launch_address: "https://wiki.example.com",
    grants: 1,
    oidc: { redirect_addresses: ["https://wiki.example.com"], public: false },
  });
  await page.getByRole("button", { name: "I have saved it" }).click();
  await page.getByRole("button", { name: "Add an app" }).click();
  await page.getByRole("button", { name: /Any app with OpenID Connect/ }).click();
  await page.getByLabel("What is it called?").fill("Wiki");
  await page.getByLabel("Its address").fill("other.example.com");
  await page.getByLabel("Yes", { exact: true }).check();
  await expect(page.getByText("Not saved yet")).toHaveCount(0);
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByText("Another app is called this already.")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByLabel("What is it called?")).toHaveCount(0);
});

test("an app whose setting nobody knows yet is added, and its page says how to go on", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen("/login/generic_oauth");
  await page.goto(`${home}/apps`);
  await page.getByRole("button", { name: "Add an app" }).click();
  await page.getByRole("button", { name: /Any app with OpenID Connect/ }).click();
  await page.getByLabel("What is it called?").fill("Stock room");
  await page.getByLabel("I am not sure").check();
  await page.getByLabel("Its address").fill("no address at all");
  await page.getByRole("button", { name: "Add the app" }).click();
  // What is wrong with the address is said at the address, though no other was made of it.
  await expect(page.getByLabel("Its address")).toBeFocused();
  await page.getByLabel("Its address").fill(app.address);
  await page.getByRole("button", { name: "Add the app" }).click();

  const top = page.locator(".top");
  await expect(top).toContainText("Nobody can sign in to Stock room yet");
  await expect(top).toContainText("often under Authentication or Security");
  await expect(top).toContainText(
    `Does Stock room (${app.address}) have a setting for single sign-on`,
  );
  expect(await copy(page, "the question")).toContain("who may come in?");
  await expect(page.getByText("Client ID")).toHaveCount(0);
  await expect(page.getByText("Now connect it")).toHaveCount(0);
  const before = await ask<Made>(page, hallkeep, "GET", "/apps/stock-room");
  expect(before.oidc).toMatchObject({ redirect_addresses: [], public: false });

  // Later they know: it is connected from here, with a secret that they see.
  await page.reload();
  await page.getByRole("button", { name: "It has that setting" }).click();
  await expect(top).toContainText("Stock room is added. Now connect it.");
  const client_id = await copy(page, "Client ID");
  const client_secret = await copy(page, "client secret");
  const issuer = await copy(page, "Issuer address");
  app.use({ issuer, client_id, client_secret });
  await page.getByRole("button", { name: "I have saved it" }).click();
  const first = await open(page, /^Open Stock room/);
  await expect(first.getByRole("heading", { level: 1 })).toBeVisible();
  await first.close();
  await page.getByRole("button", { name: "Allow it" }).click();
  const second = await open(page, /^Open Stock room/);
  await expect(second.getByText("Hello Robin Vega")).toBeVisible();
  await second.close();
  await expect(page.getByText("You signed in to Stock room just now.")).toBeVisible();
  app.stop();

  // One with no such setting gets a front check, with the same one press.
  await page.getByRole("button", { name: "Add an app" }).click();
  await page.getByRole("button", { name: /Any app with OpenID Connect/ }).click();
  await page.getByLabel("What is it called?").fill("Rota");
  await page.getByLabel("Its address").fill("rota.example.com");
  await page.getByLabel("I am not sure").check();
  await page.getByRole("button", { name: "Add the app" }).click();
  await page.getByRole("button", { name: "It has none" }).click();
  await expect(page.getByRole("heading", { name: "Copy the proxy key now" })).toBeVisible();
  const made = await ask<{ oidc: { front_check_address: string | null } }>(
    page,
    hallkeep,
    "GET",
    "/apps/rota",
  );
  expect(made.oidc.front_check_address).toContain("rota.example.com");
  // Gone to and come back, it is not said to be just added.
  await page.reload();
  await expect(page.getByText("Nobody has signed in to Rota yet.")).toBeVisible();
  await expect(page.getByText("Is your proxy set up?")).toBeVisible();
  await expect(page.getByText("Now connect it")).toHaveCount(0);
});

/** The id of the reader's own place in the organization. */
async function me(page: Page, hallkeep: Hallkeep): Promise<string> {
  const answer = await page.request.get(`${hallkeep.address}/api/v1/me`);
  const [organization] = (await answer.json()).organizations;
  return organization.caller_id;
}

/** Turns away whoever opens the app, and gives the number that they are shown. */
async function reference(page: Page, app: App): Promise<string> {
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  const shown = await tab.getByText("give them this number").textContent();
  await tab.close();
  return /[0-9A-Z]{4}-[0-9A-Z]{4}/.exec(shown ?? "")?.[0] ?? "";
}

/** Goes from the number to what stopped it, as whoever is told it would. */
async function look(page: Page, home: string, number: string) {
  await page.goto(home);
  await page.getByRole("combobox").fill(number);
  await page.getByRole("option", { name: /was not/ }).click();
  await page.getByRole("button", { name: "Why it stopped, and how to mend it" }).click();
}

test("a wrong address and a missing grant are each mended from their number", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: [`${app.address}/back`] },
  });
  app.use(made.settings);

  const wrong = await reference(page, app);
  await look(page, home, wrong);
  await expect(page.getByText("They differ only in the path.")).toBeVisible();
  await page.getByRole("button", { name: "Allow this address" }).click();
  // Nobody was given access, which would stop the next try: its mend is offered at once.
  await expect(page.getByText("One more thing stands in the way.")).toBeVisible();
  await expect(page.getByText("would stop at something else")).toHaveCount(0);
  // What was asked for is not left beside what was there before.
  await expect(page.getByText(`It may use: ${app.address}/callback`)).toBeAttached();
  const mended = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  // Added beside what was there.
  expect(mended.oidc.redirect_addresses.sort()).toEqual([
    `${app.address}/back`,
    `${app.address}/callback`,
  ]);

  await expect(beside(page).getByText("given access to Metrics")).toBeVisible();
  await page.getByRole("button", { name: "Give yourself access" }).click();
  await expect(page.getByText("This is mended now. Open Metrics again.")).toBeFocused();
  await expect.poll(async () => (await ask<Made>(page, hallkeep, "GET", "/apps/metrics")).grants).toBe(1);
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  app.stop();
});

test("a path that is not written down whole is typed in, where the page leads", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen("/apps/user_oidc/code");
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "files",
    title: "Files",
    oidc: { redirect_addresses: [`${app.address}/`] },
  });
  app.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", {
    app: made.id,
    person: await me(page, hallkeep),
  });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  const tried = await open(page, /^Open Files/);
  await expect(tried.getByRole("heading", { level: 1 })).toBeVisible();
  await tried.close();
  await expect(page.getByText("There is no button for this one")).toBeVisible();
  await expect(page.getByRole("button", { name: /Allow/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Type the address in" }).click();
  await expect(page.locator("details.advanced")).toHaveAttribute("open");
  const added = page.locator('input[name="oidc.redirect_addresses[1]"]');
  await expect(added).toBeFocused();
  await added.fill(`${app.address}/apps/user_oidc/code`);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("form", { name: "Its settings" }).getByText("Saved")).toBeVisible();
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  app.stop();
});

test("an address at another place is shown and never added with a press", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: ["https://metrics.example.com/callback"] },
  });
  app.use(made.settings);
  await look(page, home, await reference(page, app));
  await expect(page.getByText("whoever answers there can sign in to Metrics")).toBeVisible();
  await expect(page.getByRole("button", { name: "Allow this address" })).toHaveCount(0);
  await expect(beside(page)).not.toContainText("/api/v1");
  app.stop();
});

test("a wrong secret says so, and the button for a new one stands there", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: [`${app.address}/callback`] },
  });
  app.use({ ...made.settings, client_secret: "not-the-secret" });
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: await me(page, hallkeep) });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  const tab = await open(page, /^Open Metrics/);
  // The tab is filled a moment after it opens: what the app then says is waited for.
  await expect(tab.getByText("invalid_client")).toBeVisible();
  await tab.close();
  const top = page.locator(".top");
  await expect(top.getByText("make a new one, as here")).toBeVisible();
  // It never worked, so it did not stop working: loaded again it is still being set up.
  await page.reload();
  await expect(page.getByText("Nobody has signed in to Metrics yet.")).toBeVisible();
  await expect(page.getByText("It stopped working")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Metrics/ }).first()).not.toContainText(
    "Does not work",
  );
  await page.getByText("Something in this app's name was stopped").click();
  const note = page.locator("details.quiet-details[open]");
  await expect(note.getByRole("button", { name: "Make a new one" })).toBeVisible();
  // Behind "Why?" there is no connection to point at: the button and the secret are there.
  const log = await ask<{ items: { kind: string; reference: string | null }[] }>(
    page,
    hallkeep,
    "GET",
    "/audit-log?kind=app_request_refused",
  );
  await page.goto(`${home}/apps?open=why.${log.items[0]?.reference}`);
  await beside(page).getByRole("button", { name: "Make a new one" }).click();
  await page.getByRole("button", { name: "Yes, make a new secret" }).click();
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  await expect(page.getByText("under Connection")).toHaveCount(0);
  app.stop();
});

test("what others lose is said, when the app is open to them", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.route("**/apps/*/organizations*", async (route) => {
    const answer = await route.fetch();
    const body = await answer.json();
    body.items.push({ ...body.items[0], id: crypto.randomUUID(), open: true });
    await route.fulfill({ response: answer, json: body });
  });
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  const dialog = page.getByRole("alertdialog");
  const others = "People of another organization use it too";
  await page.getByRole("button", { name: "Make a new one" }).click();
  await expect(dialog).toContainText(others);
  await dialog.getByRole("button", { name: "Keep the one it has" }).click();
  await page.locator("details.advanced > summary").click();
  for (const [button, keep] of [
    ["Turn Wiki off", "Keep Wiki on"],
    ["Remove Wiki", "Keep Wiki"],
  ] as const) {
    await page.getByRole("button", { name: button }).click();
    await expect(dialog).toContainText(others);
    await dialog.getByRole("button", { name: keep, exact: true }).click();
  }
});

test("what is copied as a file, planned again, changes nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups } = await northwind(hallkeep, page);
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: 'Metrics "live"',
    launch_address: "https://metrics.example.com/",
    oidc: {
      redirect_addresses: ["https://metrics.example.com/a", "https://metrics.example.com/b"],
      logout_addresses: ["https://metrics.example.com/bye"],
      pkce_required: false,
      groups_in_id_token: true,
      profile_in_id_token: true,
      offline_access: true,
      outlasts_sign_out: true,
      tell_sign_out_address: "https://metrics.example.com/out",
    },
  });
  const there = `/apps/${made.id}`;
  await ask(page, hallkeep, "POST", `${there}/front-check`, {
    host: "metrics.example.com",
    proxy_networks: ["192.0.2.0/24"],
    refuse_sent_headers: false,
  });
  await ask(page, hallkeep, "POST", `${there}/roles`, { name: "editor", title: "Editor" });
  await ask(page, hallkeep, "POST", `${there}/roles`, { name: "viewer", title: "Can look" });
  const give = (to: object) => ask(page, hallkeep, "POST", "/access", { app: made.id, ...to });
  await give({ group: groups.get("front-desk"), role: "editor" });
  await give({ group: groups.get("bookkeeping") });
  await give({ person: await me(page, hallkeep), role: "viewer" });
  await ask(page, hallkeep, "PATCH", there, { enabled: false });

  await page.goto(`${home}/apps?open=app.${made.id}`);
  // The one of this app, which is there once all that is in it has been read.
  await beside(page).getByRole("button", { name: "Copy as…" }).click();
  const file = await copy(page, "file");
  const path = test.info().outputPath("hallkeep.toml");
  await writeFile(path, file);
  hallkeep.manage();
  const plan = JSON.parse(hallkeep.run("plan", path, "--json"));
  expect(plan.changes, `${file}\n${JSON.stringify(plan, null, 2)}`).toEqual([]);
  expect(plan.left).toEqual([]);
  expect(plan.empty).toBe(true);
});

test("turning off, removing and a new secret say first who loses what", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  const dialog = page.getByRole("alertdialog");

  await page.getByRole("button", { name: "Make a new one" }).click();
  await expect(dialog).toContainText("Nobody can sign in to Wiki through Hallkeep until you paste");
  await expect(dialog).toContainText("6 people use Wiki.");
  await dialog.getByRole("button", { name: "Yes, make a new secret" }).click();
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  await page.getByRole("button", { name: "I have saved it" }).click();

  // Somebody else changes it: nothing is done, it is said, and the next press is on what is there.
  await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Handbook" });
  await expect(page.getByRole("button", { name: "Remove Wiki" })).toBeHidden();
  await page.locator("details.advanced > summary").click();
  await page.getByRole("button", { name: "Turn Wiki off" }).click();
  await expect(dialog).toContainText("6 people can no longer sign in to Wiki.");
  await dialog.getByRole("button", { name: "Yes, turn Wiki off" }).click();
  await expect(dialog.getByText("version_old")).toBeVisible();
  await dialog.getByRole("button", { name: "Yes, turn Handbook off" }).click();
  await expect(page.getByText("Handbook is turned off. Nobody can sign in to it.")).toBeVisible();
  await page.getByRole("button", { name: "Turn Handbook on" }).click();
  // Nobody ever signed in to it, and it was not added a moment ago.
  await expect(beside(page).getByText("Nobody has signed in to Handbook yet.")).toBeVisible();
  await expect(beside(page).getByText("Handbook is added")).toHaveCount(0);

  await page.getByRole("button", { name: "Remove Handbook" }).click();
  await expect(dialog).toContainText("All access to it that was given.");
  await dialog.getByRole("button", { name: "Yes, remove Handbook" }).click();
  await expect(page).toHaveURL(`${home}/apps`);
  await expect(page.getByRole("button", { name: /Handbook/ })).toHaveCount(0);
});

test("removing an app says what goes for good with it", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = apps.get("wiki");
  const nothing = { ids: 0, saml: false, accounts: 0, accounts_known: false };
  let goes = nothing;
  await page.route(`**/apps/${wiki}`, async (route) => {
    const answer = await route.fetch();
    const body = await answer.json();
    expect(body.for_good).toEqual(nothing);
    await route.fulfill({ response: answer, json: { ...body, for_good: goes } });
  });
  const dialog = page.getByRole("alertdialog");
  const open = async () => {
    await page.goto(`${home}/apps?open=app.${wiki}`);
    await page.locator("details.advanced > summary").click();
    await page.getByRole("button", { name: "Remove Wiki" }).click();
    await expect(dialog).toContainText("6 people can no longer sign in to Wiki.");
  };
  await open();
  // It is no setting, and so none that the page has no place for.
  await expect(page.getByText("no place here")).toHaveCount(0);
  await expect(dialog).not.toContainText("for good");
  await expect(dialog).not.toContainText("nobody can make again");
  goes = { ids: 37, saml: true, accounts: 3, accounts_known: true };
  await open();
  await expect(dialog).toContainText("37 people are known there by an id of their own");
  await expect(dialog).toContainText("What was set up in it for SAML goes for good");
  await expect(dialog).toContainText("What is known of the accounts that 3 people have or may have in it");
});

test("what comes to go for good while the dialog is open is said before the app is removed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = apps.get("wiki") ?? "";
  const sent: (string | null)[] = [];
  page.on("request", (request) => {
    if (request.method() === "DELETE") sent.push(new URL(request.url()).searchParams.get("for_good"));
  });
  await page.goto(`${home}/apps?open=app.${wiki}`);
  await page.locator("details.advanced > summary").click();
  await page.getByRole("button", { name: "Remove Wiki" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("6 people can no longer sign in to Wiki.");
  await expect(dialog).not.toContainText("nobody can make again");

  await hallkeep.database`INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
    SELECT organization_id, ${wiki}, person_id, 'robin-before' FROM memberships
    WHERE organization_id = (SELECT organization_id FROM apps WHERE id = ${wiki}) LIMIT 1`;
  const yes = dialog.getByRole("button", { name: "Yes, remove Wiki" });
  await yes.click();
  await expect(dialog.getByText("goes_for_good")).toBeVisible();
  await expect(dialog.getByText("1 person is known there by an id of their own")).toHaveCount(1);
  await ask(page, hallkeep, "GET", `/apps/${wiki}`);

  await yes.click();
  await expect(page).toHaveURL(`${home}/apps`);
  await expect(page.getByRole("button", { name: /^App Wiki/ })).toHaveCount(0);
  expect(sent).toEqual(["", "ids"]);
});

test("a secret that nobody saved is called lost, and another is offered", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  page.on("dialog", (dialog) => dialog.accept());
  const apps = `${hallkeep.address}/console/northwind-dental/apps`;
  await page.goto(`${apps}?open=new-app.any`);
  await add(page, "Wiki", "wiki.example.com");
  await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
  await page.reload();
  await expect(page.getByText("Lost: nobody saved it")).toBeVisible();
  await expect(page.getByText("Saved, not shown again")).toHaveCount(0);
  await page.getByRole("button", { name: "Make a new one" }).click();
  await page.getByRole("button", { name: "Yes, make a new secret" }).click();
  await page.getByRole("button", { name: "I have saved it" }).click();
  await page.reload();
  await expect(page.getByText("Saved, not shown again")).toBeVisible();
});

test("a secret whose answer was lost is not called saved", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  await page.route("**/organizations/*/apps", async (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    await route.fetch();
    await route.abort();
  });
  await page.getByLabel("Yes", { exact: true }).check();
  await page.getByLabel("What is it called?").fill("Wiki");
  await page.getByLabel("Its address").fill("wiki.example.com");
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByText("may have been added or not")).toBeVisible();
  await page.unroute("**/organizations/*/apps");
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByText("Lost: nobody saved it")).toBeVisible();
});

/** Asks to sign in to an app as anybody may who knows its client id, with no session at all. */
async function stranger(hallkeep: Hallkeep, app: Made, address: string) {
  const asked = new URLSearchParams({
    client_id: app.settings.client_id,
    redirect_uri: address,
    response_type: "code",
    scope: "openid",
    code_challenge: "a".repeat(43),
    code_challenge_method: "S256",
  });
  const answer = await fetch(`${hallkeep.address}/oauth/authorize?${asked}`, {
    redirect: "manual",
  });
  expect(answer.status).toBe(400);
}

test("what got through wins over a link that was stopped right after it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: [`${app.address}/callback`] },
  });
  app.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: await me(page, hallkeep) });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  await page.getByRole("link", { name: /^Open Metrics/ }).evaluate((link) => {
    link.setAttribute("href", "about:blank");
  });
  await (await open(page, /^Open Metrics/)).close();
  await expect(page.getByText("Waiting for Metrics to send you to Hallkeep")).toBeVisible();

  // Both happen between two looks of the page.
  const looks = "**/explanation?*person=*";
  let go = () => {};
  const held = new Promise<void>((done) => {
    go = done;
  });
  await page.route(looks, async (route) => {
    await held;
    await route.fallback();
  });
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  await tab.close();
  const asked = new URLSearchParams({
    client_id: made.settings.client_id,
    redirect_uri: `${app.address}/logout`,
  });
  await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`);
  go();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByText("You signed in to Metrics just now.")).toBeVisible();
  await expect(page.getByText("did not get in")).toHaveCount(0);
  app.stop();
});

test("a renewal that got no answer is not said to have lost the secret", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.route("**/apps/*/secret", (route) => route.abort());
  await page.getByRole("button", { name: "Make a new one" }).click();
  await page.getByRole("button", { name: "Yes, make a new secret" }).click();
  await page.getByRole("button", { name: "Keep the one it has" }).click();
  await expect(page.getByText("It is not known whether a new secret was made.")).toBeVisible();
  await expect(page.getByText("Lost: nobody saved it")).toHaveCount(0);
});

/** What stands in the place of the question for anything but the reader's own watched try. */
async function careful(page: Page) {
  await expect(page.getByText("wants people sent back to")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Allow it" })).toHaveCount(0);
  await expect(page.getByText("It may use").first()).toBeVisible();
  await expect(page.getByText("Only if that address belongs to")).toBeVisible();
  // Said once, of nobody who is not known to have asked, and that it can be left alone.
  await expect(page.getByText("Somebody asked in")).toBeVisible();
  await expect(page.getByText("A link on any page can ask that.")).toHaveCount(1);
  await expect(page.getByText("leave this as it is")).toBeVisible();
}

test("a stranger's request does not make the page of a new app ask", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen();
  // Added here just now, with its right address.
  await add(page, "Metrics", `${app.address}/callback`);
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  const logout = `${app.address}/logout`;
  await stranger(hallkeep, made, logout);

  // Before the page watches: it stays a new app, and what was stopped is there for who asks.
  await page.reload();
  await expect(page.getByText("Nobody has signed in to Metrics yet.")).toBeVisible();
  await expect(page.getByText("wants people sent back to")).toHaveCount(0);
  await page.getByText("Something in this app's name was stopped").click();
  await careful(page);

  // While it watches: a request without the reader's session is not the reader's try.
  const tab = await open(page, /^Open Metrics/);
  await tab.close();
  await stranger(hallkeep, made, logout);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForTimeout(2500);
  await expect(page.getByText("wants people sent back to")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Allow it" })).toHaveCount(0);
  const after = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  expect(after.oidc.redirect_addresses).toEqual([`${app.address}/callback`]);
  app.stop();
});

test("what a link on a page asked before the button was pressed is not the try", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen("/login/generic_oauth");
  await add(page, "Metrics", app.address);
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  // With the reader's own browser, as a link that they pressed elsewhere would be.
  const asked = new URLSearchParams({
    client_id: made.settings.client_id,
    redirect_uri: `${app.address}/logout`,
  });
  await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`);
  // The app of this test is never opened: nothing is tried after the press.
  await page.getByRole("link", { name: /^Open Metrics/ }).evaluate((link) => {
    link.setAttribute("href", "about:blank");
  });
  await (await open(page, /^Open Metrics/)).close();
  await page.waitForTimeout(2500);
  await expect(page.getByText("wants people sent back to")).toHaveCount(0);
  await expect(page.getByText("Waiting for Metrics to send you to Hallkeep")).toBeVisible();
  app.stop();
});

/** The reads that the page's watch makes. */
const LOOKS = "**/explanation?*person=*";

/** A new app on its page, whose own try will stop: it comes back to a path that nobody was told. */
async function untried(hallkeep: Hallkeep, page: Page) {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen("/login/generic_oauth");
  await add(page, "Metrics", app.address);
  app.use((await ask<Made>(page, hallkeep, "GET", "/apps/metrics")).settings);
  // What the page reads on coming to the app is in, so what is met next is the press's own.
  await page.waitForLoadState("networkidle");
  return app;
}

/** Opens the app, which is turned away at once, and comes back. */
async function turnedAway(page: Page) {
  const tab = await open(page, /^Open Metrics/);
  await expect(tab.getByRole("heading", { level: 1 })).toBeVisible();
  await tab.close();
}

test("a try is told also when the read at the press fails", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await untried(hallkeep, page);
  // As a browser does when a network comes or goes: what is under way breaks off.
  await page.route(LOOKS, (route) => route.abort("connectionfailed"), { times: 1 });
  await turnedAway(page);
  await expect(page.getByText("Metrics wants people sent back to")).toBeVisible();
  app.stop();
});

test("a try that the page could not look before is said so, and the next one is told", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const app = await untried(hallkeep, page);
  // No answer until the app has been opened and has turned the reader away.
  let go = () => {};
  const held = new Promise<void>((done) => {
    go = done;
  });
  await page.route(LOOKS, async (route) => {
    await held;
    await route.fallback().catch(() => {});
  });
  await turnedAway(page);
  go();
  await page.unroute(LOOKS);
  await expect(page.getByText("Hallkeep did not answer in time, so this page cannot tell how this try ends.")).toBeVisible();
  await expect(page.getByText("Waiting for Metrics")).toHaveCount(0);

  await turnedAway(page);
  await expect(page.getByText("Metrics wants people sent back to")).toBeVisible();
  await expect(page.getByText("Hallkeep did not answer in time")).toHaveCount(0);
  app.stop();
});

test("the page does not go on saying that it waits when it looks no more", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.clock.install();
  const app = await untried(hallkeep, page);
  await page.getByRole("link", { name: /^Open Metrics/ }).evaluate((link) => {
    link.setAttribute("href", "about:blank");
  });
  await (await open(page, /^Open Metrics/)).close();
  const waiting = page.getByText("Waiting for Metrics to send you to Hallkeep");
  await expect(waiting).toBeVisible();
  await page.clock.fastForward("06:00");
  await expect(waiting).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Open Metrics and sign in" })).toBeVisible();
  app.stop();
});

test("an app that worked before is told the careful way", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: [`${app.address}/callback`] },
  });
  app.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: await me(page, hallkeep) });
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  await tab.close();
  await ask(page, hallkeep, "PATCH", `/apps/${made.id}`, {
    oidc: { redirect_addresses: [`${app.address}/elsewhere`] },
  });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  // Said quietly, of a change that is this organization's: others may have signed in since.
  await expect(
    page.getByText("Nobody of Northwind Dental has signed in since it was changed on"),
  ).toBeVisible();
  await expect(page.getByRole("link", { name: /^Open Metrics/ }).first()).toHaveClass(/button-main/);
  const again = await open(page, /^Open Metrics/);
  await expect(again.getByRole("heading", { level: 1 })).toBeVisible();
  await again.close();
  await expect(page.getByText("You did not get in.")).toBeVisible();
  await careful(page);
  app.stop();
});

/** Signs in to an app whose answer never reaches it, so that it never comes for the code. */
async function lose(page: Page, app: App) {
  app.deaf = true;
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Gone.")).toBeVisible();
  await tab.close();
  app.deaf = false;
}

/** The time for the codes that nobody came for is over. */
const expire = (hallkeep: Hallkeep) =>
  hallkeep.database`UPDATE auth_codes SET expires_at = least(expires_at, now()) WHERE used_at IS NULL`;

test("a code that nobody came for is not taken for an app that works", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const app = await App.listen();
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    oidc: { redirect_addresses: [`${app.address}/callback`] },
  });
  app.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: await me(page, hallkeep) });
  await lose(page, app);
  await expire(hallkeep);
  await page.goto(`${home}/apps?open=app.${made.id}`);
  await expect(page.getByText("Nobody has signed in to Metrics yet.")).toBeVisible();
  await expect(page.getByText("it was sent somebody and never came for them")).toBeVisible();
  await expect(page.getByText("It works.")).toHaveCount(0);

  // One that worked: one closed tab says nothing, three of them want a look.
  const tab = await page.context().newPage();
  await tab.goto(app.address);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  await tab.close();
  await lose(page, app);
  await expire(hallkeep);
  await page.reload();
  await expect(page.getByText("It works.")).toBeVisible();
  await lose(page, app);
  await lose(page, app);
  await expire(hallkeep);
  await page.reload();
  await expect(
    page.getByText("It is not known whether it still works: the last 3 sign-ins"),
  ).toBeVisible();
  await expect(page.getByText("It works.")).toHaveCount(0);
  await expect(page.getByRole("link", { name: /^Open Metrics/ }).first()).toHaveClass(/button-go/);
  app.stop();
});

test("an app behind a front check is told the careful way", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  await page.getByLabel("No, it has none").check();
  await add(page, "Status page", "status.example.com");
  await page.getByRole("button", { name: "I have saved it" }).click();
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/status-page");
  await page.getByRole("link", { name: /^Open Status page/ }).evaluate((link) => {
    link.setAttribute("href", "about:blank");
  });
  await (await open(page, /^Open Status page/)).close();
  // The tab is filled only once the page watches.
  await expect(page.getByText("Waiting for Status page to send you to Hallkeep")).toBeVisible();
  const asked = new URLSearchParams({
    client_id: made.settings.client_id,
    redirect_uri: "https://status.example.com/logout",
    response_type: "code",
    scope: "openid",
  });
  await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`);
  await expect(page.getByText("You did not get in.")).toBeVisible();
  await careful(page);
});

test("that an app can do without a secret is said, with the command for it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.getByText("It asks for more addresses").click();
  await expect(page.getByText("where no secret can be kept")).toBeVisible();
  expect(await copy(page, "The command")).toBe(
    "hallkeep app add wiki --public --redirect 'https://wiki.example.com/callback'",
  );
});

test("an app without single sign-on gets a front check, its file and its key once", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  await page.getByLabel("No, it has none").check();
  await add(page, "Status page", "https://status.example.com/");
  const key = await copy(page, "proxy key");
  expect(key).toMatch(/^hk_proxy_/);
  const file = await copy(page, "configuration");
  expect(file).toContain("status.example.com {");
  expect(file).not.toContain("wiki.example.com");
  // Whoever copies it does not have the page beside it, so it is named in full.
  expect(file).toContain("https://github.com/Zabaca/hallkeep/blob/main/docs/front-check/README.md");
  expect(file).not.toContain("../README.md");
  expect(file).not.toContain(key);
  await page.getByLabel("nginx").check();
  await expect(page.getByText("The configuration (wiki.conf.template)")).toBeVisible();
  expect(await copy(page, "configuration")).toContain("server_name status.example.com;");
  await page.getByRole("button", { name: "I have saved it" }).click();
  await page.reload();
  await expect(page.getByText("Saved, not shown again")).toBeVisible();
  await expect(beside(page)).not.toContainText(key);
  await page.getByRole("button", { name: "Make a new one" }).click();
  await expect(page.getByRole("alertdialog")).toContainText(
    "Nobody reaches Status page until the proxy has the new one.",
  );
});

test("a host that is taken leaves no app behind", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  const there = `/apps/${apps.get("wiki")}/front-check`;
  await ask(page, hallkeep, "POST", there, { host: "status.example.com" });
  await page.goto(`${home}/apps?open=new-app.any`);
  await page.getByLabel("No, it has none").check();
  await page.getByLabel("What is it called?").fill("Status page");
  await page.getByLabel("Its address").fill("status.example.com");
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(page.getByText("host_taken")).toBeVisible();
  await page.getByLabel("Its address").fill("other.example.com");
  await page.getByRole("button", { name: "Add the app" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Status page");
  await expect(page.getByText("The configuration (Caddyfile)")).toBeVisible();
});

test("every setting that was made through the API is on the page and stays", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const oidc = {
    redirect_addresses: ["https://metrics.example.com/a", "https://metrics.example.com/b"],
    logout_addresses: ["https://metrics.example.com/bye"],
    pkce_required: false,
    groups_in_id_token: true,
    profile_in_id_token: true,
    offline_access: true,
    outlasts_sign_out: true,
    tell_sign_out_address: "https://metrics.example.com/out",
  };
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    launch_address: "https://metrics.example.com/",
    oidc,
  });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  await expect(page.getByText("Nobody can use Metrics yet")).toBeVisible();
  await expect(page.locator("details.advanced")).not.toHaveAttribute("open");
  await expect(page.getByText("12 settings, 7 not the usual")).toBeVisible();
  await page.locator("details.advanced > summary").click();
  const form = page.getByRole("form", { name: "Its settings" });
  for (const value of [...oidc.redirect_addresses, ...oidc.logout_addresses]) {
    await expect(form.locator(`input[value="${value}"]`)).toBeVisible();
  }
  await expect(form.getByRole("checkbox", { name: /PKCE is needed/ })).not.toBeChecked();
  await expect(page.getByText("This page has no place for")).toHaveCount(0);

  await form.getByLabel("What people call it").fill("Numbers");
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await expect(form.getByText("Saved")).toBeVisible();
  const after = await ask<{ oidc: object; title: string }>(page, hallkeep, "GET", "/apps/metrics");
  expect(after).toMatchObject({ title: "Numbers", oidc });
});

test("the settings of a front check are on the page too", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const there = `/apps/${apps.get("wiki")}/front-check`;
  const check = {
    host: "wiki.example.com",
    proxy_networks: ["192.0.2.0/24"],
    refuse_sent_headers: false,
  };
  await ask(page, hallkeep, "POST", there, check);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await expect(page.getByText("15 settings, 2 not the usual")).toBeVisible();
  await expect(page.getByText("does not look whether a visitor sent headers")).toBeVisible();
  await page.locator("details.advanced > summary").click();
  const form = page.getByRole("form", { name: "Its front check" });
  await expect(form.getByLabel("Its host")).toHaveValue(check.host);
  await expect(form.locator('input[value="192.0.2.0/24"]')).toBeVisible();
  await expect(form.getByRole("checkbox", { name: /Refuse visitors/ })).not.toBeChecked();
  await expect(page.getByText("It belongs to the front check.")).toBeVisible();
  await form.getByRole("checkbox", { name: /Refuse visitors/ }).check();
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await expect(form.getByText("Saved")).toBeVisible();
  expect(await ask(page, hallkeep, "GET", there)).toMatchObject({
    ...check,
    refuse_sent_headers: true,
  });
});

test("an app that has no way in says so first", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "status",
    title: "Status page",
    oidc: { public: true },
  });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  await expect(page.getByText("Nobody can sign in to Status page yet")).toBeVisible();
  // It was not told where it is opened, so there is nothing to connect it to with a press.
  await expect(page.getByText("Then add an address under Advanced")).toBeVisible();
  await expect(page.getByRole("button", { name: "It has that setting" })).toHaveCount(0);
});

test("somebody else changed the same setting, and both are shown", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.locator("details.advanced > summary").click();
  await page.getByLabel("What people call it").fill("Handbook");
  await ask(page, hallkeep, "PATCH", `/apps/${apps.get("wiki")}`, { title: "Knowledge" });
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Use theirs")).toBeVisible();
});

test("what the API says of an app's sign-ins is what the pages say", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const at = new Date().toISOString();
  const nothing = {
    ever_worked: true,
    last_at: null,
    reference: null,
    stopped_since: null,
    why: null,
    why_since: null,
    unfinished: null,
  };
  let sign_ins: object = { ...nothing, state: "works", last_at: at };
  await page.route(/\/apps(\/[^/?]+)?(\?.*)?$/, async (route) => {
    if (route.request().method() !== "GET" || !route.request().url().includes("/api/")) {
      return route.fallback();
    }
    const answer = await route.fetch();
    const body = await answer.json();
    const marked = (app: { name: string }) =>
      app.name === "wiki" ? { ...app, sign_ins } : app;
    const json = "items" in body ? { ...body, items: body.items.map(marked) } : marked(body);
    await route.fulfill({ response: answer, json });
  });
  const wiki = `${home}/apps?open=app.${apps.get("wiki")}`;
  await page.goto(wiki);
  await expect(page.getByText("It works.")).toBeVisible();
  await expect(page.getByText("Last sign-in today at")).toBeVisible();
  sign_ins = { ...nothing, state: "not_known", why: "long_ago" };
  await page.goto(wiki);
  await expect(page.getByText("Nobody has signed in lately.")).toBeVisible();
  sign_ins = { ...nothing, state: "stopped", stopped_since: at };
  await page.goto(`${home}/apps`);
  await expect(page.getByRole("button", { name: /Wiki/ })).toContainText("Does not work");
  // One that nobody ever got into is being set up, whatever was sent in its name.
  sign_ins = { ...nothing, state: "stopped", stopped_since: at, ever_worked: false };
  await page.reload();
  await expect(page.getByRole("button", { name: /Wiki/ })).toHaveText("App Wiki");
  await page.unrouteAll({ behavior: "wait" });
});

test("whoever may only look is offered no change", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) {
      one.permissions = ["read", "read_audit_log"];
      one.role = "auditor";
    }
    await route.fulfill({ response: answer, json: me });
  });
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Wiki");
  await expect(page.getByRole("button", { name: "Add an app" })).toHaveCount(0);
  for (const name of [/Make a new one/, /Turn Wiki off/, /Remove Wiki/, /Take access/, "Let in"]) {
    await expect(page.getByRole("button", { name })).toHaveCount(0);
  }
  await expect(page.getByLabel("Let someone in")).toHaveCount(0);
  await page.locator("details.advanced > summary").click();
  await expect(page.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);
  await page.goto(`${home}/apps?open=new-app.any`);
  await expect(page.getByLabel("What is it called?")).toHaveCount(0);
});

test("the log holds only known words of what an app sends wrong", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const [{ client_id, address }] = await hallkeep.database`SELECT client_id,
    redirect_addresses[1] AS address FROM oidc_connections WHERE app_id = ${apps.get("wiki")}`;
  const scope = `<img src=x onerror=alert(1)>${"a".repeat(300)}`;
  const asked = new URLSearchParams({
    client_id,
    redirect_uri: address,
    response_type: "code",
    scope,
  });
  const refused = await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`, {
    maxRedirects: 0,
  });
  expect(refused.headers()["location"]).toContain("error=invalid_scope");
  await page.goto(home);
  await expect(page.getByText("what it sent was wrong (scope)")).toBeVisible();
  await expect(page.getByText("(unknown, 4 characters)")).toBeVisible();
  await expect(page.getByText("onerror")).toHaveCount(0);
});

pictures(async ({ look, page, hallkeep, apps }) => {
  await look("apps", "/apps");
  await look("app-never-tried", `/apps?open=app.${apps.get("wiki")}`);
  const front = await ask(page, hallkeep, "POST", "/apps", {
    name: "status",
    title: "Status page",
    oidc: { public: true },
  });
  await ask(page, hallkeep, "POST", `/apps/${front.id}/front-check`, {
    host: "status.example.com",
  });
  await look("app-front-check", `/apps?open=app.${front.id}`, () =>
    expect(page.getByText("Let nothing but the proxy reach Status page")).toBeVisible(),
  );
  // The careful way, of a request that nobody watched being sent; and a secret that nobody saved.
  const [{ client_id }] = await hallkeep.database`SELECT client_id FROM oidc_connections
    WHERE app_id = ${apps.get("wiki")}`;
  const asked = new URLSearchParams({
    client_id,
    redirect_uri: "https://wiki.example.com/logout",
  });
  await page.request.get(`${hallkeep.address}/oauth/authorize?${asked}`);
  await look("app-careful", `/apps?open=app.${apps.get("wiki")}`, async () => {
    await page.getByText("Something in this app's name was stopped").click();
    await expect(page.getByText("leave this as it is")).toBeVisible();
  });
  await look("app-lost-secret", `/apps?open=app.${apps.get("nextcloud")}`, async () => {
    const mark = `hallkeep:secret:${apps.get("nextcloud")}`;
    await page.evaluate((name) => localStorage.setItem(name, "waiting"), mark);
    await page.reload({ waitUntil: "networkidle" });
    await expect(page.getByText("Lost: nobody saved it")).toBeVisible();
  });
  // How an app that once worked stands, which no test can bring about in a moment.
  const at = new Date().toISOString();
  for (const [name, why, unfinished] of [
    ["app-changed", "changed", null],
    ["app-unfinished", "unfinished", 3],
  ] as const) {
    const there = `**/api/v1/organizations/*/apps/${apps.get("grafana")}`;
    await page.route(there, async (route) => {
      const answer = await route.fetch();
      const body = await answer.json();
      const sign_ins = { ...body.sign_ins, state: "not_known", ever_worked: true, why };
      const json = { ...body, sign_ins: { ...sign_ins, why_since: at, unfinished } };
      await route.fulfill({ response: answer, json });
    });
    await look(name, `/apps?open=app.${apps.get("grafana")}`, () =>
      expect(page.getByText(/signed in since it was changed|not known whether/)).toBeVisible(),
    );
    await page.unroute(there);
  }
  await look("app-advanced", `/apps?open=app.${apps.get("grafana")}`, async () => {
    await page.locator("details.advanced > summary").click();
  });
  await look("app-remove", `/apps?open=app.${apps.get("nextcloud")}`, async () => {
    await page.locator("details.advanced > summary").click();
    await page.getByRole("button", { name: "Remove Nextcloud" }).click();
    await expect(page.getByRole("alertdialog")).toBeVisible();
  });
});

test("the 40th app opens where the reader is, and is read to its end beside a list that stays", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const names = Array.from({ length: 40 }, (_, at) => String(at + 1).padStart(2, "0"));
  for (const n of names) {
    await ask(page, hallkeep, "POST", "/apps", {
      name: `app-${n}`,
      title: `Practice ${n}`,
      oidc: { redirect_addresses: [`https://app-${n}.example.com/callback`] },
    });
  }
  await page.setViewportSize({ width: 1440, height: 700 });
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps`);
  const list = page.locator(".leaf-list");
  const row = list.getByRole("button", { name: "App Practice 40" });
  await row.scrollIntoViewIfNeeded();
  const down = () => page.evaluate(() => window.scrollY);
  const was = await down();
  // Within a pixel, which a part of a pixel is rounded to.
  const still = async () => expect(Math.abs((await down()) - was)).toBeLessThanOrEqual(2);
  expect(was).toBeGreaterThan(500);
  await row.click();
  const opened = beside(page).getByRole("heading", { level: 1 });
  await expect(opened).toHaveText("Practice 40");
  await expect(opened).toBeInViewport();
  await still();

  // Longer than the screen: its own end is reached, and the list has not moved.
  await page.locator("details.advanced > summary").click();
  const last = page.getByRole("button", { name: "Copy as…" }).last();
  await expect(last).not.toBeInViewport();
  await beside(page).hover();
  await expect(async () => {
    await page.mouse.wheel(0, 2000);
    await expect(last).toBeInViewport({ timeout: 100 });
  }).toPass();
  await page.mouse.wheel(0, 2000);
  await expect(row).toBeInViewport();
  if (process.env.SHOTS !== undefined) {
    await page.screenshot({ path: "shots/console-long-1440-light.png" });
  }
  await still();

  // The next one is read from its top.
  await list.getByRole("button", { name: "App Practice 39" }).click();
  await expect(opened).toHaveText("Practice 39");
  await expect(opened).toBeInViewport();
});

test("an app that shows its own address is given it, and the first try goes through", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen("/login/generic_oauth");
  await add(page, "Metrics", app.address);
  // What comes with the page, already worded, is said.
  const added = "Metrics is added. Now connect it.";
  await expect(page.getByRole("log").filter({ hasText: added })).toBeAttached();
  // The page has one first heading, that of what is open.
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Metrics");
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  const secret = await page.locator(".secret-value code").innerText();
  app.use({ ...made.settings, client_secret: secret });
  const field = page.getByLabel("Does Metrics show you an address to give back");
  await field.fill(`${app.address}/login/generic_oauth`);
  await page.getByRole("button", { name: "Add the address" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Added." })).toContainText(
    `${app.address}/login/generic_oauth`,
  );
  await expect(field).toHaveValue("");
  const now = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  expect(now.oidc.redirect_addresses).toEqual([
    app.address,
    `${app.address}/login/generic_oauth`,
  ]);
  const tab = await open(page, /^Open Metrics/);
  await expect(tab.getByText("Hello Robin Vega")).toBeVisible();
  await tab.close();
  await expect(page.getByText("It works.")).toBeVisible();
  await expect(page.getByText("has not asked Hallkeep for the name")).toHaveCount(0);
  app.stop();
});

test("an app that never asks who came is let be, and the page says what to try", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen();
  app.asksNothing = true;
  await add(page, "Metrics", `${app.address}/callback`);
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  const secret = await page.locator(".secret-value code").innerText();
  app.use({ ...made.settings, client_secret: secret });
  await hallkeep.database`UPDATE person_emails SET verified_at = now()`;
  const comes = async (says: string) => {
    const tab = await open(page, /^Open Metrics/);
    await expect(tab.getByText(says)).toBeVisible();
    await tab.close();
    await expect(page.getByText("You signed in to Metrics just now.")).toBeVisible();
  };
  await comes("No address for you.");
  // Nothing is wrong as far as anybody here knows.
  await expect(page.getByText("It works.")).toBeVisible();
  const hint = page.getByText("has not asked Hallkeep for the name or the address yet");
  await expect(hint).toContainText("Only if it says that it has none");

  await page.locator("details.advanced > summary").click();
  await page.getByRole("checkbox", { name: /^Name and address, also in the ID token/ }).check();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect
    .poll(async () => (await ask<Made>(page, hallkeep, "GET", "/apps/metrics")).oidc)
    .toMatchObject({ profile_in_id_token: true, groups_in_id_token: false });
  await page.reload();
  await page.locator("details.connection > summary").click();
  await comes("Hello robin@example.com");
  await expect(hint).toHaveCount(0);
  app.stop();
});

test("a try that was refused is shown to an owner who has no access, without a reload", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const app = await App.listen("/login/generic_oauth");
  const made = await ask<Made>(page, hallkeep, "POST", "/apps", {
    name: "metrics",
    title: "Metrics",
    launch_address: app.address,
    oidc: { redirect_addresses: [`${app.address}/back`] },
  });
  app.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: people.get("Ana Duarte") });
  await page.goto(`${home}/apps?open=app.${made.id}`);
  const tab = await open(page, /^Open Metrics/);
  const refused = tab.getByRole("link", { name: "See what to change" });
  await expect(refused).toBeVisible();
  // The console's page says it by itself, and asks.
  await expect(page.getByText("Metrics wants people sent back to")).toBeVisible();
  await expect(page.getByText("Waiting for Metrics to send you to Hallkeep")).toHaveCount(0);
  // And the link of the refusal leads there too.
  await refused.click();
  await expect(tab).toHaveURL(/\/console\/northwind-dental\?open=why\./);
  await expect(beside(tab).getByText("They differ only in the path.")).toBeVisible();
  await tab.close();
  app.stop();
});

test("whoever can use an app already is not said to be nobody", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("grafana")}`);
  const find = page.getByLabel("Let someone in");
  await find.fill("Priya");
  await offered(page, "Priya Natarajan").click();
  await expect(find).toHaveValue("");
  await find.fill("Priya");
  await expect(beside(page).getByText("They can use it already.")).toBeVisible();
  await find.fill("Nobody at all");
  await expect(beside(page).getByText("No person or group here is called that.")).toBeVisible();

  // Taking one's own access is giving it up, not taking it from somebody.
  await find.fill("Robin");
  await offered(page, "Robin Vega").click();
  await page.getByRole("button", { name: "Take access away from Robin Vega" }).click();
  await expect(beside(page)).toContainText(/You gave up your own access to .*Grafana/);
});

test("the next name, typed before somebody is let in, stays when the answer comes", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("grafana")}`);
  const find = page.getByLabel("Let someone in");
  await find.fill("Priya");
  const answer = await holdBack(page, /\/access$/, "POST");
  await offered(page, "Priya Natarajan").click();
  await find.fill("Jonas");
  answer();
  const who = page.getByRole("list", { name: "Who can use it", exact: true });
  await expect(who).toContainText("Priya Natarajan");
  await expect(find).toHaveValue("Jonas");
  // What was typed to find somebody is done with, once that one is let in.
  await offered(page, "Jonas Weber").click();
  await expect(who).toContainText("Jonas Weber");
  await expect(find).toHaveValue("");
});

test("that somebody was not let in stays told, with their name, while the next one is typed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("grafana")}`);
  await page.route(/\/access$/, async (route) => {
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
  const find = page.getByLabel("Let someone in");
  await find.fill("Priya");
  await offered(page, "Priya Natarajan").click();
  const told = beside(page).getByRole("alert").filter({ hasText: "Priya Natarajan was not let in" });
  await expect(told).toContainText("It changed meanwhile");
  // Their line goes, and what was said of them does not go with it.
  await find.fill("Jonas");
  await expect(offered(page, "Jonas Weber")).toBeVisible();
  await expect(offered(page, "Priya Natarajan")).toHaveCount(0);
  await expect(told).toBeVisible();
  // Nor does it go with what is done for somebody else.
  await page.unroute(/\/access$/);
  await offered(page, "Jonas Weber").click();
  await expect(page.getByRole("list", { name: "Who can use it", exact: true })).toContainText(
    "Jonas Weber",
  );
  await expect(told).toBeVisible();
  // It goes when it is put away.
  await told.getByRole("button", { name: "Put away" }).click();
  await expect(told).toHaveCount(0);
  await expect(find).toBeFocused();
});

test("the next address, typed before one is added, stays when the answer comes", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/apps?open=new-app.any`);
  const app = await App.listen("/login/generic_oauth");
  await add(page, "Metrics", app.address);
  const field = page.getByLabel("Does Metrics show you an address to give back");
  await field.fill(`${app.address}/first`);
  const answer = await holdBack(page, /\/apps\/[^/]+$/, "PATCH");
  await page.getByRole("button", { name: "Add the address" }).click();
  await field.fill(`${app.address}/second`);
  answer();
  await expect(page.getByRole("status").filter({ hasText: "Added." })).toContainText("/first");
  await expect(field).toHaveValue(`${app.address}/second`);
  app.stop();
});

test("that the rules allow it is not said to mean that the app is connected", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.getByText("Check it for somebody else").click();
  // Before anything is asked, where it is asked.
  await expect(beside(page)).toContainText("shows only at the first sign-in.");
  await page.getByLabel("Who", { exact: true }).fill("Ana");
  await page.getByRole("button", { name: "Check", exact: true }).first().click();
  await expect(beside(page)).toContainText("Ana Duarte can open Wiki.");
});

test("who lacks a first or a last name is named with the app, and written on their page", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = `${home}/apps?open=app.${apps.get("wiki")}`;
  await page.goto(wiki);
  await page.locator("details.advanced > summary").click();
  const form = page.getByRole("form", { name: "Its settings" });
  await form.getByRole("checkbox", { name: /It needs a first and a last name/ }).check();
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await expect(form.getByText("Saved")).toBeVisible();
  // Everyone at the practice may use the wiki, and none of them has given the two.
  const unnamed = page.getByRole("list", { name: "Who lacks a first or a last name" });
  const lacks = page.getByText(/people in this organization who can use it lack a first or a last/);
  await expect(lacks).toBeVisible();
  const count = await unnamed.getByRole("listitem").count();
  await unnamed.getByRole("button", { name: /Ana Duarte/ }).click();
  // Their page is open where the two are written, and nothing is filled in from the name.
  const first = page.getByLabel("First name");
  const last = page.getByLabel("Last name");
  await expect(first).toBeFocused();
  await expect(first).toHaveValue("");
  await expect(last).toHaveValue("");
  await first.fill("Ana");
  await last.fill("Duarte");
  const names = page.getByRole("form", { name: "Their names and address" });
  await names.getByRole("button", { name: "Save", exact: true }).click();
  await expect(names.getByText("Saved")).toBeVisible();
  await page.goto(wiki);
  await expect(unnamed.getByRole("listitem")).toHaveCount(count - 1);
  await expect(unnamed.getByRole("button", { name: /Ana Duarte/ })).toHaveCount(0);
  // Where the two cannot be looked up, the page says that and not nothing.
  await hallkeep.database`ALTER TABLE memberships RENAME COLUMN given_name TO gone`;
  await page.reload();
  await expect(page.getByText("could not be looked up")).toBeVisible();
  await expect(unnamed).toHaveCount(0);
});
