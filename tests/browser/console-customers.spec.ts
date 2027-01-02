import type { Browser, Page } from "@playwright/test";
import { ask, beside, comesBackTo, held, heldBack, northwind, title } from "./console.ts";
import { Device } from "./device.ts";
import { expect, Hallkeep, test } from "./hallkeep.ts";

/** Makes a customer of Wiki, whose owner then joins at a device of their own. */
async function lakeside(browser: Browser, hallkeep: Hallkeep, page: Page, app: string) {
  const address = "sam.ito@example.com";
  const made = await ask(page, hallkeep, "POST", `/apps/${app}/customers`, {
    title: "Lakeside Bakery",
    owner: address,
  });
  const context = await browser.newContext();
  const sam = await context.newPage();
  await Device.in(context, sam);
  await sam.goto(await hallkeep.mailbox.invitation(address));
  await sam.getByLabel("Your name").fill("Sam Ito");
  await sam.getByLabel("Your name").press("Enter");
  await expect(sam).toHaveURL(/\/(apps|console\/customer-[0-9a-f]+)$/);
  return { sam, id: made.id, home: `${hallkeep.address}/console/${made.id}` };
}

test("the admin of a customer has three places, and sees who can open the app", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { apps } = await northwind(hallkeep, page);
  const { sam, id, home } = await lakeside(browser, hallkeep, page, apps.get("wiki") ?? "");

  await sam.goto(home);
  const nav = sam.getByRole("navigation");
  await expect(nav.getByRole("link")).toHaveText(["People", "Sign-in", "Organization"]);
  await expect(sam.getByRole("banner")).toContainText("Lakeside Bakery in Wiki");
  await expect(sam).toHaveTitle("People · Lakeside Bakery in Wiki");
  await expect(sam.getByRole("main").getByRole("button", { name: /Sam Ito/ })).toContainText("Can open Wiki");
  await expect(sam.getByRole("button", { name: "Add people" })).toHaveCount(0);
  await expect(sam.getByRole("checkbox", { name: /They can open Wiki once they join/ })).toBeChecked();
  await sam.getByLabel("Email address").fill("kim@example.com");
  await sam.getByLabel("Email address").press("Enter");
  await expect(sam.getByText("A link to join is on its way to kim@example.com.")).toBeVisible();
  await expect(sam.getByRole("main").getByRole("button", { name: /kim@example.com/ })).toBeVisible();
  await sam.getByRole("main").getByRole("button", { name: /kim@example.com/ }).click();
  await expect(beside(sam).getByText("They can open Wiki once they join.")).toBeVisible();
  // Unticked, the invitation gives no app.
  await sam.goto(home);
  await sam.getByRole("checkbox", { name: /They can open Wiki once they join/ }).uncheck();
  await sam.getByLabel("Email address").fill("lee@example.com");
  await sam.getByLabel("Email address").press("Enter");
  await sam.getByRole("main").getByRole("button", { name: /lee@example.com/ }).click();
  await expect(beside(sam).getByText("No groups.")).toBeVisible();
  await expect(beside(sam).getByText("They can open Wiki once they join.")).toHaveCount(0);
  await sam.goto(home);
  await expect(sam.getByRole("main").getByRole("button", { name: /Sam Ito/ })).toContainText("Can open Wiki");

  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await sam.setViewportSize({ width, height: 900 });
    await sam.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await held(sam, "customer-people", `${width}-${colorScheme}`);
  }

  await nav.getByRole("link", { name: "Sign-in" }).click();
  await expect(sam).toHaveTitle("Sign-in · Lakeside Bakery in Wiki");
  await expect(sam.getByRole("list", { name: "Sign-in" }).getByRole("button")).toHaveCount(3);
  await held(sam, "customer-sign-in", "1440");

  await nav.getByRole("link", { name: "Organization" }).click();
  await sam.getByRole("button", { name: "Change the name" }).click();
  await beside(sam).getByLabel("What people call it").fill("Lakeside Breads");
  await beside(sam).getByRole("button", { name: "Save" }).click();
  await expect(sam.getByRole("banner")).toContainText("Lakeside Breads");
  await held(sam, "customer-organization", "1440");
  // By another short name the same pages stay, and the address says the new one.
  await beside(sam).getByLabel("Short name").fill("lakeside-breads");
  await beside(sam).getByRole("button", { name: "Save" }).click();
  await expect(sam).toHaveURL(/\/console\/lakeside-breads\/organization\?open=setting\.name$/);
  await expect(beside(sam).getByLabel("Short name")).toHaveValue("lakeside-breads");
  await expect(beside(sam).getByText("Saved")).toBeVisible();

  await sam.goto(`${hallkeep.address}/console/northwind-dental`);
  await expect(title(sam)).toHaveText("This is not an organization of yours");
  await held(sam, "customer-not-theirs", "1440");

  // Whoever belongs to more than this one reads beside it whose customer it is.
  await hallkeep.database`INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
    SELECT gen_random_uuid(), ${id}, person_id, name, address, true FROM memberships
    WHERE address = 'robin@example.com'`;
  await hallkeep.database`INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m
    JOIN roles r ON r.organization_id = m.organization_id AND r.app_id IS NULL AND r.key = 'admin'
    WHERE m.organization_id = ${id} AND m.address = 'robin@example.com'`;
  await page.goto(`${hallkeep.address}/console/northwind-dental`);
  await page.getByRole("banner").getByRole("button", { name: "Robin Vega" }).click();
  await expect(page.getByRole("menuitem", { name: /Lakeside/ })).toHaveText("Lakeside Breads Wiki");

  await sam.goto(`${home}/organization`);
  await expect(sam.getByRole("button", { name: "End Lakeside Breads" })).toHaveCount(0);
  const taken = sam.waitForEvent("download");
  await sam.getByRole("link", { name: "Download the log" }).click();
  await taken;
  await expect(sam.getByText("ask Northwind Dental about that.")).toBeVisible();
  const back = "it can still be brought back: ask Northwind Dental, who can ask whoever runs Hallkeep.";
  await expect(sam.getByText(back)).toBeVisible();
  await sam.getByRole("button", { name: "End Lakeside Breads" }).click();
  await expect(sam.getByText("whoever is in it now stays in until it ends that itself.")).toBeVisible();
  await sam.getByRole("button", { name: "Yes, end Lakeside Breads" }).click();
  await expect(sam).not.toHaveURL(/\/console\//);
});

/** The app stands in no list of theirs, so it is taken and given where the person is. */
test("the app is taken from a person and given back where they are open", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { apps } = await northwind(hallkeep, page);
  const { sam, home } = await lakeside(browser, hallkeep, page, apps.get("wiki") ?? "");
  await sam.goto(home);
  await expect(sam.getByText("by their email addresses, one at a time.")).toBeVisible();

  // Beside them the list is narrow, and the tick is read there all the same.
  await sam.getByRole("main").getByRole("button", { name: /Sam Ito/ }).click();
  const tick = sam.getByText("They can open Wiki once they join", { exact: true });
  expect((await tick.boundingBox())?.height).toBeLessThan(80);
  await beside(sam).getByRole("button", { name: "Take Wiki away" }).click();
  await expect(beside(sam).getByText("From then on they can sign in to Wiki.")).toBeVisible();
  await held(sam, "customer-person", "1440");
  await beside(sam).getByRole("button", { name: "Let them open Wiki" }).click();
  await expect(beside(sam).getByRole("button", { name: "Take Wiki away" })).toBeVisible();
});

/** Taking the app takes the role in it with it, which is asked about; a role is given on the app's page. */
test("a role in the app is taken only after a question", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { apps } = await northwind(hallkeep, page);
  const wiki = apps.get("wiki") ?? "";
  const role = await ask(page, hallkeep, "POST", `/apps/${wiki}/roles`, { name: "editor", title: "Editor" });
  const { sam, id, home } = await lakeside(browser, hallkeep, page, wiki);
  const mine = await sam.request.get(`${hallkeep.address}/api/v1/organizations/${id}/people`);
  const { items } = (await mine.json()) as { items: { id: string }[] };
  const person = items[0]?.id ?? "";
  const given = await sam.request.post(`${hallkeep.address}/api/v1/organizations/${id}/access`, {
    headers: { origin: hallkeep.address },
    data: { app: wiki, person, role: role.id },
  });
  expect(given.ok()).toBe(true);

  await sam.goto(`${home}/people?open=person.${person}`);
  const take = beside(sam).getByRole("button", { name: "Take Wiki away" });
  await take.click();
  const asked = sam.getByRole("alertdialog");
  await expect(asked).toContainText("Their role in Wiki, Editor, goes with it.");
  await expect(asked).toContainText("Letting them open Wiki again here gives no role.");
  await expect(asked).toContainText("whoever is in it now stays in until it ends that itself.");
  await expect(asked.getByRole("button", { name: "Leave it" })).toBeFocused();
  for (const [width, colorScheme] of [
    [360, "dark"],
    [1440, "light"],
  ] as const) {
    await sam.setViewportSize({ width, height: 900 });
    await sam.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await held(sam, "customer-take-role", `${width}-${colorScheme}`);
  }
  await asked.getByRole("button", { name: "Leave it" }).click();
  await expect(take).toBeVisible();
  await take.click();
  const yes = asked.getByRole("button", { name: "Yes, take Wiki away" });
  await expect(yes).not.toHaveAttribute("aria-disabled", "true");
  await yes.click();
  await expect(asked).toHaveCount(0);
  await expect(beside(sam).getByRole("button", { name: "Let them open Wiki" })).toBeFocused();
});

/** What a group gives stays, so the question says only what goes, and what stays. */
test("a role that a group gives too is not said to go", async ({ hallkeep, device: _, page, browser }) => {
  const { apps } = await northwind(hallkeep, page);
  const wiki = apps.get("wiki") ?? "";
  const role = async (name: string, title: string) =>
    (await ask(page, hallkeep, "POST", `/apps/${wiki}/roles`, { name, title })).id;
  const [editor, author] = [await role("editor", "Editor"), await role("author", "Author")];
  const { sam, id, home } = await lakeside(browser, hallkeep, page, wiki);
  const api = `${hallkeep.address}/api/v1/organizations/${id}`;
  const headers = { origin: hallkeep.address };
  const post = async (path: string, data: object) => {
    const answer = await sam.request.post(`${api}${path}`, { headers, data });
    expect(answer.ok(), `${path}: ${await answer.text()}`).toBe(true);
    return (await answer.json()) as { id: string };
  };
  const { items } = (await (await sam.request.get(`${api}/people`)).json()) as { items: { id: string }[] };
  const person = items[0]?.id ?? "";
  const group = await post("/groups", { name: "editors", title: "Editors" });
  await post(`/groups/${group.id}/members`, { person });
  await post("/access", { app: wiki, group: group.id, role: editor });
  await post("/access", { app: wiki, person, role: editor });

  await sam.goto(`${home}/people?open=person.${person}`);
  const goesOn = "which stays, with the role Editor. Their sign-ins to Wiki go on.";
  await expect(beside(sam).getByText(goesOn)).toBeVisible();
  await expect(beside(sam).getByText("ends their sign-ins")).toHaveCount(0);
  // No role goes, so nothing is asked.
  await beside(sam).getByRole("button", { name: "Take Wiki away" }).click();
  await expect(beside(sam).getByText("They have Wiki through a group, so it is changed there")).toBeVisible();
  await expect(sam.getByRole("alertdialog")).toHaveCount(0);

  await post("/access", { app: wiki, person, role: author });
  await sam.reload();
  await beside(sam).getByRole("button", { name: "Take Wiki away" }).click();
  const asked = sam.getByRole("alertdialog");
  await expect(asked).toContainText("Their role in Wiki, Author, goes with it.");
  await expect(asked).toContainText(`They also have it through a group, ${goesOn}`);
  await expect(asked).not.toContainText("gives no role");
  await expect(asked).not.toContainText("sign-ins to Wiki end");
});

/** They have no Home, so the first page says it. */
test("what waits for a yes is said on the first page of a customer", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { apps } = await northwind(hallkeep, page);
  const { sam, id, home } = await lakeside(browser, hallkeep, page, apps.get("wiki") ?? "");
  const api = `${hallkeep.address}/api/v1/organizations/${id}`;
  const made = await sam.request.post(`${api}/keys`, {
    headers: { origin: hallkeep.address },
    data: { agent: "helper-bot", role: "admin" },
  });
  const { secret } = (await made.json()) as { secret: string };
  const asks = async (address: string) => {
    const answer = await fetch(`${api}/invitations`, {
      method: "POST",
      headers: { authorization: `Bearer ${secret}`, "content-type": "application/json" },
      body: JSON.stringify({ address, role: "admin" }),
    });
    expect(answer.status).toBe(202);
  };
  await sam.goto(home);
  await expect(sam.getByRole("main").getByRole("button", { name: /Sam Ito/ })).toBeVisible();
  await expect(sam.getByRole("link", { name: "Read and answer" })).toHaveCount(0);

  await asks("kim@example.com");
  await sam.reload();
  const line = sam.locator(".waiting.asked");
  await expect(line).toContainText("The agent “helper-bot” waits for a yes.");
  const answer = line.getByRole("link", { name: "Read and answer" });
  await expect(answer).toHaveAttribute("href", /\/approvals\/[^/]+\/[^/]+$/);
  for (const [width, colorScheme] of [
    [360, "dark"],
    [360, "light"],
    [1440, "dark"],
    [1440, "light"],
  ] as const) {
    await sam.setViewportSize({ width, height: 900 });
    await sam.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await held(sam, "customer-asked", `${width}-${colorScheme}`);
  }

  await asks("lee@example.com");
  await sam.reload();
  await expect(line).toContainText("2 things wait for a yes.");
  await expect(answer).toHaveAttribute("href", "/approvals");
  await answer.click();
  await expect(sam).toHaveURL(`${hallkeep.address}/approvals`);
});

test("an app's own key is let make customers, and the words about a key for it say so", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const grafana = `${home}/apps?open=app.${apps.get("grafana")}`;
  await page.goto(grafana);
  const advanced = beside(page).locator("details.advanced");
  await advanced.locator("summary").click();
  await expect(advanced.getByText("a person here is asked.")).toBeVisible();
  await advanced.getByRole("button", { name: "Let it make customers without asking" }).click();
  await expect(advanced.getByRole("button", { name: "Ask a person again" })).toBeVisible();
  await expect(advanced.getByText("without asking you.")).toBeVisible();

  await page.goto(`${home}/agents`);
  await page.getByRole("button", { name: "Add an agent" }).first().click();
  const form = beside(page);
  await form.getByText("Changes things, as an admin does").click();
  await form.locator("details.advanced summary").click();
  const said = "With a key for Grafana, its server makes customers without asking anybody";
  await expect(form.getByText(said)).toHaveCount(0);
  await form.getByRole("checkbox", { name: "Grafana" }).check();
  await expect(form.getByText(said)).toBeVisible();
  await form.getByLabel("Name").fill("grafana-server");
  await form.getByRole("button", { name: "Add the agent" }).click();
  await expect(beside(page).getByText(said)).toBeVisible();

  await page.goto(grafana);
  await beside(page).locator("details.advanced summary").click();
  await beside(page).getByRole("button", { name: "Ask a person again" }).click();
  await expect(beside(page).getByText("a person here is asked.")).toBeVisible();
});

test("an admin is not told to answer what only an owner may", async ({ hallkeep, device: _, page, browser }) => {
  const { apps } = await northwind(hallkeep, page);
  const { sam, id, home } = await lakeside(browser, hallkeep, page, apps.get("wiki") ?? "");
  const api = `${hallkeep.address}/api/v1/organizations/${id}`;
  const headers = { origin: hallkeep.address };
  await sam.request.post(`${api}/invitations`, { headers, data: { address: "kim@example.com", role: "admin" } });
  const context = await browser.newContext();
  const kim = await context.newPage();
  await Device.in(context, kim);
  await kim.goto(await hallkeep.mailbox.invitation("kim@example.com"));
  await kim.getByLabel("Your name").fill("Kim Adler");
  await kim.getByLabel("Your name").press("Enter");
  await expect(kim).toHaveURL(/\/(apps|console\/customer-[0-9a-f]+)$/);
  const made = await sam.request.post(`${api}/keys`, { headers, data: { agent: "owner-bot", role: "owner" } });
  const { secret } = (await made.json()) as { secret: string };
  const asked = await fetch(`${api}/invitations`, {
    method: "POST",
    headers: { authorization: `Bearer ${secret}`, "content-type": "application/json" },
    body: JSON.stringify({ address: "lee@example.com", role: "owner" }),
  });
  expect(asked.status).toBe(202);
  await kim.goto(home);
  await expect(kim.getByRole("main").getByRole("button", { name: /Sam Ito/ })).toBeVisible();
  await kim.waitForLoadState("networkidle");
  await expect(kim.getByRole("link", { name: "Read and answer" })).toHaveCount(0);
});

test("a role with the title of one that a group gives is still asked about", async ({ hallkeep, device: _, page, browser }) => {
  const { apps } = await northwind(hallkeep, page);
  const wiki = apps.get("wiki") ?? "";
  const role = async (name: string) =>
    (await ask(page, hallkeep, "POST", `/apps/${wiki}/roles`, { name, title: "Editor" })).id;
  const [one, other] = [await role("editor"), await role("wiki-editor")];
  const { sam, id, home } = await lakeside(browser, hallkeep, page, wiki);
  const api = `${hallkeep.address}/api/v1/organizations/${id}`;
  const headers = { origin: hallkeep.address };
  const post = async (path: string, data: object) =>
    (await (await sam.request.post(`${api}${path}`, { headers, data })).json()) as { id: string };
  const { items } = (await (await sam.request.get(`${api}/people`)).json()) as { items: { id: string }[] };
  const person = items[0]?.id ?? "";
  const group = await post("/groups", { name: "editors", title: "Editors" });
  await post(`/groups/${group.id}/members`, { person });
  await post("/access", { app: wiki, group: group.id, role: one });
  await post("/access", { app: wiki, person, role: other });
  await sam.goto(`${home}/people?open=person.${person}`);
  await beside(sam).getByRole("button", { name: "Take Wiki away" }).click();
  const asked = sam.getByRole("alertdialog");
  await expect(asked).toBeVisible();
  // Two of one title are told apart by their short names.
  await expect(asked).toContainText("Their role in Wiki, Editor (wiki-editor), goes with it.");
  await expect(asked).toContainText("which stays, with the role Editor (editor).");
  await sam.setViewportSize({ width: 360, height: 900 });
  await sam.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await held(sam, "customer-take-twin-role", "360-dark");
});

test("a link that a customer's admin cannot be shown is not said to have gone by letter", async ({
  device: _,
  page,
  browser,
}) => {
  // With no mail server, whoever invites is handed the link.
  const hallkeep = await Hallkeep.start({
    HALLKEEP_MAIL_HOST: undefined,
    HALLKEEP_MAIL_PORT: undefined,
    HALLKEEP_MAIL_SECURITY: undefined,
    HALLKEEP_MAIL_SENDER: undefined,
  });
  try {
    const { apps } = await northwind(hallkeep, page);
    const { link: joins, id } = await ask(page, hallkeep, "POST", `/apps/${apps.get("wiki")}/customers`, {
      title: "Lakeside Bakery",
      owner: "sam.ito@example.com",
    });
    const context = await browser.newContext();
    const sam = await context.newPage();
    await Device.in(context, sam);
    await sam.goto(joins);
    await sam.getByLabel("Your name").fill("Sam Ito");
    await sam.getByLabel("Your name").press("Enter");
    await expect(sam).toHaveURL(/\/(apps|console\/customer-[0-9a-f]+)$/);

    await sam.goto(`${hallkeep.address}/console/${id}`);
    const answered = await heldBack(sam, /\/invitations$/);
    await sam.getByLabel("Email address").fill("kim@example.com");
    await sam.getByLabel("Email address").press("Enter");
    const { link } = (await answered.answer) as { link: string };
    expect(link).toContain("/invitation/");
    // By a password only, Sam has still to show one.
    await hallkeep.database`UPDATE organizations SET rules = '{"methods": ["password"]}' WHERE id = ${id}`;
    await comesBackTo(sam, sam.getByRole("alertdialog", { name: /asks for another sign-in/ }));
    await sam.getByRole("button", { name: "Look at this page first" }).click();
    await answered.letCome();
    await expect(sam.locator("body")).not.toContainText(link);
    await expect(sam.getByText("A link to join is on its way")).toHaveCount(0);

    await hallkeep.database`UPDATE organizations SET rules = '{}' WHERE id = ${id}`;
    const lost = sam.getByText("Lost: nobody saw the invitation link for kim@example.com.");
    await comesBackTo(sam, lost);
    await sam.unrouteAll({ behavior: "ignoreErrors" });
    await sam.getByRole("link", { name: "Open the invitation" }).click();
    await beside(sam).getByRole("button", { name: "Make a new link to hand on" }).click();
    await expect(beside(sam).locator(".secret-value code")).toContainText("/invitation/");
    await expect(lost).toHaveCount(0);
    await context.close();
  } finally {
    await hallkeep.stop();
  }
});
