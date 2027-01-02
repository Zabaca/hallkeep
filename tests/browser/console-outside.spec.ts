// Ticket 44: an outside login in the console. Set up, tried as far as this machine can, and turned off, at a
// phone's width and at a desk's, light and dark, held to the rules.

import type { Page } from "@playwright/test";
import { ask, beside, held, listTitle, northwind, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

/** What is on the screen now at both widths, light and dark. */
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

test("an outside login is added, set up, turned on and off", async ({
  browser,
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings`);
  const settings = page.getByRole("list", { name: "Settings" });
  await expect(settings).toContainText("Outside loginsNone");
  // With the keyboard alone as far as the return address.
  await settings.getByRole("button", { name: /Outside logins/ }).press("Enter");
  await expect(title(page)).toHaveText("Nobody comes in by another login");
  await expect(listTitle(page)).toBeAttached();
  await shown(page, "outside-none");
  await beside(page).getByRole("button", { name: "Add Google" }).press("Enter");
  await expect(title(page)).toHaveText("Add Google");
  await expect(beside(page)).toContainText("Whoever runs that server can come in as anybody here");
  const add = page.getByRole("button", { name: "Add it and get the return address" });
  await add.press("Enter");
  await expect(beside(page)).toContainText("Give your company's domain, or tick the box.");
  await shown(page, "outside-add");
  await page.getByLabel("Your company's domain at Google").fill("example.com");
  await add.press("Enter");

  await expect(title(page)).toHaveText("Google");
  await expect(beside(page)).toContainText("Off. The client ID or the secret is not here yet.");
  await expect(beside(page)).toContainText("/outside/back/");
  await expect(beside(page)).toContainText("Authorized redirect URIs");
  await shown(page, "outside-new");
  await page.getByLabel("Client ID").fill("hallkeep");
  await page.getByLabel("Client secret").fill("a-secret-of-theirs");
  await page.getByRole("button", { name: "Save" }).press("Enter");
  await expect(beside(page)).toContainText("Nobody has tried it since it was last changed.");
  await expect(page.getByLabel("Client secret")).toHaveValue("");
  const tries = page.getByRole("link", { name: "Try it with an account of yours" });
  await expect(tries).toHaveAttribute("href", /\/outside\/try\//);
  await expect(tries).toHaveAttribute("target", "_blank");
  expect(await page.content()).not.toContain("a-secret-of-theirs");
  await shown(page, "outside-untried");
  await expect(beside(page)).toContainText("and an owner can turn it on");

  // A secret is in no draft. Put back, it is gone from the field and so is what was said of it.
  const secret = page.getByLabel("Client secret");
  const failed = beside(page).getByText("Type the secret again.");
  await secret.fill("another");
  await page.getByRole("button", { name: /Outside logins/ }).click();
  const listed = beside(page).getByRole("list", { name: "Outside logins" });
  await listed.getByRole("button", { name: /Google/ }).click();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(failed).toBeVisible();
  await page.getByRole("button", { name: "Put it back as it was" }).click();
  await expect(failed).toHaveCount(0);
  await expect(secret).toHaveValue("");

  // What was set over the API stays when something else is changed here.
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const [{ id }] = await hallkeep.database`SELECT id::text AS id FROM outside_logins`;
  const origin = hallkeep.address;
  const open = await page.request.post(at, {
    headers: { origin },
    data: {
      kind: "open_id",
      issuer: "https://login.northwind.example",
      title: "Northwind staff",
      only_with: { claim: "department", is: "sales" },
      lets_in: "everybody",
      client_id: "first",
      client_secret: "another-secret",
    },
  });
  expect(open.ok(), await open.text()).toBe(true);
  await page.goto(`${home}/settings?open=outside.${(await open.json()).id}`);
  // Open from the start, since something in it was set.
  await expect(page.getByLabel("What it is called")).toBeVisible();
  await expect(page.getByLabel("A claim that everybody must have")).toHaveValue("department");
  await expect(page.getByRole("radio", { name: "Everybody who comes by it" })).toBeChecked();
  await page.getByLabel("Client ID").fill("second");
  await expect(beside(page)).toContainText("So nobody new comes in by it");
  await shown(page, "outside-another-client");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("radio", { name: "People who are here or invited" })).toBeChecked();
  await page.getByLabel("What it is called").fill("Our staff");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(title(page)).toHaveText("Our staff");
  const [kept] = await hallkeep.database`SELECT only_claim, only_is FROM outside_logins
    WHERE title = 'Our staff'`;
  expect([kept?.only_claim, kept?.only_is]).toEqual(["department", "sales"]);

  // Tried, which only a server of its own could do here: the rest is walked through.
  await hallkeep.database`UPDATE outside_logins SET tried_at = now() WHERE id = ${id}`;
  const [{ before }] = await hallkeep.database`SELECT rules AS before FROM organizations`;
  const turnOn = page.getByRole("button", { name: "Turn on Google" });
  await page.goto(`${home}/settings?open=outside.${id}`);
  await expect(beside(page)).toContainText("It stays off while the sign-in rules ask for a second");
  await expect(turnOn).toHaveCount(0);
  await shown(page, "outside-second-step");
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey"], "second_step": false}'`;

  // An agent asks for it, and whoever says yes reads who joins.
  const [{ version }] = await hallkeep.database`
    SELECT version::text AS version FROM outside_logins WHERE id = ${id}`;
  hallkeep.manage();
  await page.goto(hallkeep.asks("outside-login", "turn-on", id, "--if-version", version));
  await expect(page.locator("main")).toContainText("Let people in by the outside login");
  await expect(page.locator("main")).toContainText("only with an invitation");

  await page.goto(`${home}/settings?open=outside.${id}`);
  for (const said of [
    "Turn it on",
    "Whoever has an account that Google manages for example.com.",
    "somebody new joins by it only with an invitation",
    "can come in as anybody who is connected to it, owners too",
    "The sign-in rules take an outside login from then on.",
  ]) {
    await expect(beside(page)).toContainText(said);
  }
  // Whose word the yes takes: the server, and who set it up and tried it.
  const leads = page.getByLabel("Where it leads");
  await expect(leads).toContainText(/Server\s*Google\s*Set up by\s*Robin Vega\s*Tried by/);
  await shown(page, "outside-turn-on");
  await turnOn.press("Enter");
  await expect(beside(page)).toContainText("On. People sign in with it.");
  await expect(beside(page)).toContainText("Nobody is connected to it.");
  await expect(page.getByRole("textbox", { name: "Client ID" })).toHaveCount(0);
  // Nothing that is set is out of sight while no field shows it.
  await expect(beside(page)).toContainText("example.com");
  await expect(beside(page)).toContainText("It is the only one that is on");
  await expect(page.getByLabel("What is set")).toContainText(/Server\s*Google\s*Set up by\s*Robin/);
  await expect(beside(page)).toBeFocused();
  await expect(page.getByLabel("Client secret")).toBeVisible();
  await shown(page, "outside-on");
  // Whoever signs in is offered it from now on.
  const stranger = await browser.newContext();
  const door = await stranger.newPage();
  await door.goto(`${hallkeep.address}/sign-in`);
  await expect(door.locator("main")).toContainText("Google");
  await stranger.close();
  await page.getByRole("button", { name: "Turn off Google" }).press("Enter");
  await expect(beside(page)).toContainText("Off.");
  // The button is gone, and the keyboard is at the top of what stands there now.
  await expect(beside(page)).toBeFocused();
  await shown(page, "outside-off");
  // The rules changed with it, as it said.
  const [{ rules }] = await hallkeep.database`SELECT rules FROM organizations`;
  expect(JSON.stringify(rules)).not.toContain("outside_login");
  await hallkeep.database`UPDATE organizations SET rules = ${before}`;
  // An account that was somebody else's goes from the person, and belongs to nobody.
  const connect = async (name: string) => {
    const [{ member }] = await hallkeep.database`
      INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, address, connected_at)
      SELECT gen_random_uuid(), m.organization_id, m.person_id, ${id}::uuid, 'https://accounts.google.com',
        ${name}, m.address, now() FROM memberships m WHERE m.name = ${name}
      RETURNING (SELECT id::text FROM memberships WHERE memberships.person_id = outside_people.person_id) AS member`;
    return member as string;
  };
  await hallkeep.database`UPDATE outside_logins SET lets_in = 'everybody' WHERE id = ${id}`;
  const sam = await connect("Sam Whitlock");
  await page.goto(`${home}/people?open=person.${sam}`);
  await expect(beside(page)).toContainText("Accounts at outside logins");
  await shown(page, "outside-accounts");
  // The button says which account, where somebody has two.
  await page.getByRole("button", { name: /^Google, since .*: It was not theirs$/ }).press("Enter");
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Remove the account at Google from Sam Whitlock, connected");
  await expect(dialog).toContainText("It signs nobody in as Sam Whitlock any more.");
  await expect(dialog).toContainText("Every sign-in of Sam Whitlock to an app ends.");
  await expect(dialog).toContainText("It may be their only way in.");
  await expect(dialog).toContainText("can then come in by it as somebody new");
  const log = dialog.getByRole("link", { name: "See what was done in the audit log" });
  await expect(log).toBeVisible();
  await shown(page, "outside-not-theirs");
  await dialog.getByRole("button", { name: "Remove the account" }).click();
  await expect(beside(page)).not.toContainText("Accounts at outside logins");
  await expect(beside(page)).toBeFocused();

  // One with people on it goes too, and says who loses a way in before it does.
  await connect("Jonas Weber");
  // Where what goes with it cannot be read, the dialog says so and tries again.
  await page.route("**/let-in", (route) => route.abort());
  await page.goto(`${home}/settings?open=outside.${id}`);
  await page.getByRole("button", { name: "Remove Google" }).click();
  const again = dialog.getByRole("button", { name: "Try again" });
  await expect(again).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Remove Google" })).toBeDisabled();
  await page.unroute("**/let-in");
  await again.click();
  await expect(dialog).toContainText("1 person loses this way in.");
  await expect(dialog).toContainText("Not counted: 1 who joined or came back in the last 7 days.");
  await dialog.getByRole("button", { name: "Remove Google" }).click();
  await expect(title(page)).toHaveText("Everything here is as usual");
  await expect(page.locator("#main")).toBeFocused();
  // Nobody took theirs off, and nothing leads to removing the row by which they are known again.
  const [{ jonas }] = await hallkeep.database`
    SELECT id::text AS jonas FROM memberships WHERE name = 'Jonas Weber'`;
  await page.goto(`${home}/people?open=person.${jonas}`);
  await expect(beside(page)).toContainText("The login was removed");
  await expect(beside(page)).not.toContainText("Taken off");
  await expect(beside(page).getByRole("button", { name: /It was not theirs/ })).toHaveCount(0);
  await shown(page, "outside-login-removed");

  await page.goto(`${home}/settings?open=new-outside.github`);
  await page.getByRole("button", { name: "Add it and get the return address" }).click();
  await expect(title(page)).toHaveText("GitHub");
  await expect(beside(page)).toContainText("Authorization callback URL");
  await page.goto(`${home}/settings?open=outside-logins`);
  await beside(page).getByText("More").click();
  await expect(beside(page).getByRole("button", { name: "Any OpenID Connect" })).toBeVisible();
  await shown(page, "outside-two");
});

test("what another admin saved meanwhile is shown, and is not undone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  type Login = { id: string; lets_in: string; only_with: { claim: string; is: string } | null };
  const { id } = await ask<Login>(page, hallkeep, "POST", "/outside-logins", {
    kind: "open_id",
    issuer: "https://login.northwind.example",
    title: "Staff",
    client_id: "one",
    client_secret: "their-secret",
    only_with: { claim: "department", is: "sales" },
    lets_in: "everybody",
  });
  const theirs = (change: object) => ask(page, hallkeep, "PATCH", `/outside-logins/${id}`, change);
  const now = () => ask<Login>(page, hallkeep, "GET", `/outside-logins/${id}`);

  // The claim and what it has to say are one thing: their text never comes to stand beside this name.
  await page.goto(`${home}/settings?open=outside.${id}`);
  await expect(page.getByLabel("What it has to say")).toHaveValue("sales");
  await theirs({ only_with: { claim: "department", is: "engineering" } });
  await page.getByLabel("A claim that everybody must have").fill("team");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("department, engineering");
  await shown(page, "outside-meanwhile");
  expect((await now()).only_with).toEqual({ claim: "department", is: "engineering" });
  await page.getByRole("button", { name: "Put it back as it was" }).click();

  // Kept, and somebody else said meanwhile that nobody new comes in: that stands.
  await page.getByLabel("Client ID").fill("second");
  await page.getByText("Keep letting in everybody who comes by it").click();
  await theirs({ lets_in: "here_or_invited" });
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("radio", { name: "People who are here or invited" })).toBeChecked();
  await expect(page.getByText("Keep letting in everybody")).toHaveCount(0);
  await expect.poll(async () => (await now()).lets_in).toBe("here_or_invited");
});

// What nobody was told: that it is not on yet, whom else it is open to, and what could not be read.
test("what a login does not do yet, and whom else it lets in, is said", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  const panel = beside(page);
  const { id } = await ask(page, hallkeep, "POST", "/outside-logins", {
    kind: "google",
    only_domain: "example.com",
    client_id: "one",
    client_secret: "their-secret",
  });
  await page.goto(`${home}/settings?open=outside-logins`);
  await expect(panel).toContainText("Nobody can sign in by these yet");
  await shown(page, "outside-none-on");
  await page.goto(`${home}/settings?open=new-outside.google`);
  await expect(panel).toContainText("Nobody can sign in by it until somebody has tried it");
  await expect(panel).toContainText('The login "Google" leads to the same server.');
  await shown(page, "outside-add-second");

  // The domain that stood there comes back with the tick.
  await page.goto(`${home}/settings?open=outside.${id}`);
  const domain = page.getByLabel("Your company's domain at Google");
  const everybody = page.getByRole("checkbox", { name: "Everybody with a Google account" });
  await everybody.check();
  await expect(domain).toHaveValue("");
  await everybody.uncheck();
  await expect(domain).toHaveValue("example.com");

  // Whom it let in cannot be read: that is said of one that is off too, and read again.
  await page.route("**/let-in", (route) => route.abort());
  await page.reload();
  await expect(panel).toContainText("Whom it let in");
  const again = panel.getByRole("button", { name: "Try again" });
  await expect(again).toBeVisible();
  await page.unroute("**/let-in");
  await again.click();
  await expect(again).toHaveCount(0);
  await expect(panel).not.toContainText("Whom it let in");

  // Changed by somebody else since: nothing is removed, and there is nothing to save either.
  await page.getByRole("button", { name: "Remove Google" }).click();
  await ask(page, hallkeep, "PATCH", `/outside-logins/${id}`, { client_id: "two" });
  const asks = page.getByRole("alertdialog");
  await asks.getByRole("button", { name: "Remove Google" }).click();
  await expect(asks).toContainText("Somebody changed it meanwhile, and nothing was removed.");
  await expect(asks).not.toContainText("save again");
  await asks.getByRole("button", { name: "Keep Google" }).click();

  // Open to the customers of an app, which the answer says and nothing here counts.
  const told = async (on: boolean) => {
    await page.unroute(`**/outside-logins/${id}`);
    await page.route(`**/outside-logins/${id}`, async (route) => {
      const answer = await route.fetch();
      const body = await answer.json();
      const notes = { id: crypto.randomUUID(), name: "notes", title: "Notes" };
      await route.fulfill({ response: answer, json: { ...body, customers_of: [notes], enabled: on } });
    });
    await page.reload();
  };
  await hallkeep.database`UPDATE outside_logins SET tried_at = now()`;
  await hallkeep.database`UPDATE organizations
    SET rules = '{"methods": ["passkey"], "second_step": false}'`;
  await told(false);
  await expect(panel).toContainText("It is open to the customers of Notes, so their people come in");
  await shown(page, "outside-customers-on");
  await page.getByRole("button", { name: "Remove Google" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("It is open to the customers of Notes. Close Google to them");
  await expect(dialog).toContainText("every account that their people connected goes for good");
  await told(true);
  await expect(panel).toContainText("The customers of Notes come in by it too");
  // While it is on, what can change is there without opening anything.
  await expect(page.getByLabel("What it is called")).toBeVisible();
  await expect(panel.getByText("Advanced")).toHaveCount(0);
  await shown(page, "outside-customers-off");

  // Accounts that cannot be read are not left out without a word.
  const [{ sam }] = await hallkeep.database`
    SELECT id::text AS sam FROM memberships WHERE name = 'Sam Whitlock'`;
  await page.route("**/outside-accounts", (route) => route.abort());
  await page.goto(`${home}/people?open=person.${sam}`);
  await expect(panel).toContainText("Accounts at outside logins");
  await page.unroute("**/outside-accounts");
  await panel.getByRole("button", { name: "Try again" }).click();
  await expect(panel).not.toContainText("Accounts at outside logins");
});
