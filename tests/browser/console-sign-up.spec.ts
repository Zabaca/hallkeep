// Who can sign up to an app by themselves, set on a page of the console. The pages of whoever signs up:
// sign-up.spec.ts.

import { ask, beside, northwind, pictures } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

interface SignUp {
  open: boolean;
  domains: string[];
  waits: boolean;
  own: boolean;
  organization: { title: string } | null;
}

const ANYBODY = "Anybody with an email address can sign up by themselves.";
const NOBODY = "Nobody can sign up by themselves.";

test("an admin lets people sign up, says who, and stops it", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(90_000);
  const { home, apps } = await northwind(hallkeep, page);
  const path = `/apps/${apps.get("wiki")}/sign-up`;
  const read = () => ask<SignUp>(page, hallkeep, "GET", path);
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  const panel = beside(page);
  await expect(panel).toContainText(NOBODY);
  await panel.getByRole("button", { name: "See and change who can sign up" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Wiki");

  // What comes of it stands there before anything is pressed, and follows what is chosen.
  const so = panel.getByLabel("Once people can sign up");
  await expect(so).toContainText(ANYBODY);
  await expect(so).toContainText(
    "They belong to Customers of Wiki, which is made for them, and not to Northwind Dental. Wiki opens to them at once.",
  );
  await expect(so).toContainText("nobody new can sign up to Wiki for a while");
  const owner = panel.getByLabel("Who owns the organization that is made for them");
  await expect(owner).toHaveValue("robin@example.com");
  await panel.getByText("Advanced").click();
  await panel.getByLabel("New people wait for a yes").check();
  // Its note is long, and once took all the width there is.
  const said = await panel.getByText("New people wait for a yes", { exact: true }).boundingBox();
  expect(said?.height).toBeLessThan(40);
  await expect(so).toContainText("Wiki opens to them once somebody there says yes.");
  await owner.fill("ops");
  await panel.getByRole("button", { name: "Let people sign up" }).click();
  await expect(owner).toHaveAttribute("aria-invalid", "true");
  await expect(owner).toBeFocused();
  expect((await read()).open).toBe(false);
  await owner.fill("ops@example.com");
  await panel.getByRole("button", { name: "Let people sign up" }).click();
  await expect(panel.getByRole("status").filter({ hasText: "ops@example.com" })).toBeVisible();
  await expect(panel.getByLabel("As it is now")).toContainText(ANYBODY);
  await expect(owner).toHaveCount(0);
  expect(await read()).toMatchObject({
    open: true,
    domains: [],
    waits: true,
    organization: { title: "Customers of Wiki" },
  });
  await hallkeep.mailbox.invitation("ops@example.com");

  // Fewer: a name that is none is said at its line, and nothing of the rest is lost by that.
  await panel.getByRole("button", { name: "Add another" }).click();
  const first = panel.getByLabel("Only addresses at these domains, 1", { exact: true });
  await expect(first).toBeFocused();
  await first.fill("com");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(first).toHaveAttribute("aria-invalid", "true");
  await first.fill("Northwind.example");
  await panel.getByRole("button", { name: "Save" }).click();
  const only = "Whoever has an address at northwind.example can sign up by themselves.";
  await expect(panel.getByLabel("As it is now")).toContainText(only);
  expect(await read()).toMatchObject({ open: true, domains: ["northwind.example"], waits: true });

  // Taking the last one off opens it to everybody, which is said before it is saved.
  const all = panel.getByText("Once this is saved, anybody with an email address can sign up by themselves.");
  await expect(all).toHaveCount(0);
  await first.fill("");
  await expect(all).toBeVisible();
  await panel.getByRole("button", { name: "Put it back as it was" }).click();
  await expect(all).toHaveCount(0);
  await expect(first).toHaveValue("northwind.example");

  // Stopped, and on again as it was, into the same organization, with no owner asked for.
  await panel.getByRole("button", { name: "Let nobody new sign up" }).click();
  await expect(panel.getByRole("button", { name: "Let people sign up" })).toBeVisible();
  await expect(panel).toContainText(NOBODY);
  await expect(owner).toHaveCount(0);
  expect(await read()).toMatchObject({ open: false, domains: ["northwind.example"], waits: true });
  await panel.getByRole("button", { name: "Let people sign up" }).click();
  await expect(panel.getByRole("button", { name: "Let nobody new sign up" })).toBeVisible();
  expect(await read()).toMatchObject({ open: true, domains: ["northwind.example"], waits: true });
  await panel.getByRole("button", { name: "Back to Wiki" }).click();
  await expect(panel).toContainText(only);
});

test("each makes an organization of their own only with the word on the app", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(90_000);
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = `/apps/${apps.get("wiki")}`;
  const read = () => ask<SignUp>(page, hallkeep, "GET", `${wiki}/sign-up`);
  await ask(page, hallkeep, "POST", `${wiki}/roles`, { name: "staff", title: "Staff of Northwind" });
  await page.goto(`${home}/apps?open=app-sign-up.${apps.get("wiki")}`);
  const panel = beside(page);
  const each = panel.getByLabel("Each makes an organization of their own");
  const one = panel.getByLabel("All go into one organization");
  const word = panel.getByLabel("This app keeps its customers apart by “organization”");
  const owner = panel.getByLabel("Who owns the organization that is made for them");
  const begin = panel.getByRole("button", { name: "Let people sign up" });
  await expect(one).toBeChecked();
  await expect(word).toHaveCount(0);
  await panel.getByText("Advanced").click();
  await panel.getByLabel("New people wait for a yes").check();

  // What comes of it, with the roles by name, stands there before anything is pressed.
  await each.check();
  const so = panel.getByLabel("Once people can sign up");
  await expect(so).toContainText("Each makes an organization of their own and owns it. Wiki opens to them at once.");
  await expect(so).toContainText("every role that the app has. In Wiki these are: “Staff of Northwind”. So no role may");
  await expect(panel).toContainText("whoever was ended gets back what they had.");
  await expect(owner).toHaveCount(0);
  await expect(panel.getByLabel("New people wait for a yes")).toHaveCount(0);

  // Without the word nothing is turned on, and a word on what is not chosen any more is none.
  await begin.click();
  await expect(panel.getByRole("alert")).toContainText("then tick that it does");
  await expect(word).toBeFocused();
  expect(await read()).toMatchObject({ open: false, own: false });
  await word.check();
  await one.check();
  await expect(owner).toBeVisible();
  await each.check();
  await expect(word).not.toBeChecked();
  await word.check();
  await begin.click();
  await expect(panel.getByLabel("As it is now")).toContainText("Each makes an organization of their own");
  await expect(word).toHaveCount(0);
  expect(await read()).toMatchObject({ open: true, own: true, waits: false, organization: null });

  // Stopped, it takes the word again.
  await panel.getByRole("button", { name: "Let nobody new sign up" }).click();
  await expect(begin).toBeVisible();
  await expect(each).toBeChecked();
  await expect(word).not.toBeChecked();
  await word.check();
  await begin.click();
  await expect(panel.getByRole("button", { name: "Let nobody new sign up" })).toBeVisible();

  // Back to one for all somebody has to own it, and the page goes on to say what is so until that is saved.
  await one.check();
  await expect(panel).toContainText("Whoever has made an organization of their own keeps it.");
  await owner.fill("ops@example.com");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(panel.getByRole("status").filter({ hasText: "ops@example.com" })).toBeVisible();
  await expect(panel.getByLabel("As it is now")).toContainText("They belong to Customers of Wiki");
  expect(await read()).toMatchObject({ open: true, own: false, organization: { title: "Customers of Wiki" } });

  // On, and to each their own: the roles are said again beside the word.
  await each.check();
  await expect(panel.getByRole("status").filter({ hasText: "Staff of Northwind" })).toBeVisible();
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(panel.getByRole("alert")).toContainText("then tick that it does");
  expect((await read()).own).toBe(false);
  await word.check();
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(panel.getByLabel("As it is now")).toContainText("Each makes an organization of their own");
  expect((await read()).own).toBe(true);
});

test("two admins at one page undo nothing of each other's", async ({ hallkeep, device: _, page }) => {
  test.setTimeout(90_000);
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = `/apps/${apps.get("wiki")}`;
  const read = () => ask<SignUp>(page, hallkeep, "GET", `${wiki}/sign-up`);
  /** As somebody else does it meanwhile: this page is not told. */
  const other = (method: "POST" | "DELETE", data?: object) =>
    ask(page, hallkeep, method, `${wiki}/sign-up`, data);
  await other("POST", { owner: "ops@example.com" });
  await page.goto(`${home}/apps?open=app-sign-up.${apps.get("wiki")}`);
  const panel = beside(page);
  const save = panel.getByRole("button", { name: "Save" });
  const domain = panel.getByLabel("Only addresses at these domains, 1", { exact: true });
  await panel.getByText("Advanced").click();

  // Another setting: both stay.
  await panel.getByRole("button", { name: "Add another" }).click();
  await domain.fill("a.example");
  await other("POST", { waits: true });
  await save.click();
  await expect(panel).toContainText("Saved");
  await expect(panel.getByLabel("New people wait for a yes")).toBeChecked();
  expect(await read()).toMatchObject({ domains: ["a.example"], waits: true });

  // The same setting: nothing is sent until one of the two is chosen.
  await domain.fill("mine.example");
  await other("POST", { domains: ["theirs.example"] });
  await save.click();
  await expect(panel).toContainText("Someone changed this while you were at it");
  expect((await read()).domains).toEqual(["theirs.example"]);
  await panel.getByRole("button", { name: "Use theirs" }).click();
  await expect(domain).toHaveValue("theirs.example");

  // Turned off: a form that is still open does not turn it on again by being saved.
  await domain.fill("wide.example");
  await other("DELETE");
  await save.click();
  await expect(panel).toContainText("Somebody else has stopped people from signing up meanwhile.");
  expect(await read()).toMatchObject({ open: false, domains: ["theirs.example"] });
  await expect(panel.getByRole("button", { name: "Let people sign up" })).toBeVisible();

  // On again, wider than what stands here: this one hears of it, and has changed nothing.
  await other("POST", { domains: [], waits: false });
  await panel.getByRole("button", { name: "Let people sign up" }).click();
  await expect(panel).toContainText("Somebody else has let people sign up meanwhile.");
  expect(await read()).toMatchObject({ open: true, domains: [], waits: false });
});

test("what the page has no place for is named and left alone", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  const wiki = `/apps/${apps.get("wiki")}/sign-up`;
  await ask(page, hallkeep, "POST", wiki, { own: true, keeps_apart: true });
  // As a later version of the API answers.
  await page.route(`**${wiki}`, async (route) => {
    const answer = await route.fetch();
    const json = { ...(await answer.json()), later: 3 };
    await route.fulfill({ response: answer, json });
  });
  await page.goto(`${home}/apps?open=app-sign-up.${apps.get("wiki")}`);
  const panel = beside(page);
  await expect(panel).toContainText("Each makes an organization of their own and owns it.");
  await expect(panel).not.toContainText("They belong to Customers of Wiki");
  await expect(panel).toContainText("One more setting is set that has no place here: later.");
  await panel.getByText("Advanced").click();
  await expect(panel.getByLabel("New people wait for a yes")).toHaveCount(0);
  await panel.getByRole("button", { name: "Add another" }).click();
  await panel.getByLabel("Only addresses at these domains, 1", { exact: true }).fill("a.example");
  const sent = page.waitForRequest((one) => one.method() === "POST" && one.url().endsWith(wiki));
  await panel.getByRole("button", { name: "Save" }).click();
  expect((await sent).postDataJSON()).toEqual({ domains: ["a.example"] });
  await expect(panel).toContainText("Saved");
  await page.unrouteAll({ behavior: "wait" });
});

test("without a mail server the page says that nobody can sign up, and what helps", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  // What the API says where whoever runs Hallkeep has named none.
  await page.route("**/sign-up", (route) =>
    route.request().method() === "POST"
      ? route.fulfill({
          status: 409,
          contentType: "application/problem+json",
          json: {
            code: "no_mail_server",
            title: "There is no mail server",
            detail: "Whoever runs Hallkeep has named no mail server.",
            fix: "Whoever runs Hallkeep has to name one.",
          },
        })
      : route.fallback(),
  );
  await page.goto(`${home}/apps?open=app-sign-up.${apps.get("wiki")}`);
  const panel = beside(page);
  await panel.getByRole("button", { name: "Let people sign up" }).click();
  await expect(panel.getByRole("alert")).toContainText("Whoever runs Hallkeep has to name a mail server first.");
  await expect(panel).toContainText(NOBODY);
});

pictures(async ({ look, apps, page, hallkeep }) => {
  const app = apps.get("wiki");
  const open = () => page.getByText("Advanced").last().click();
  await look("sign-up-off", `/apps?open=app-sign-up.${app}`, open);
  await look("sign-up-on-app", `/apps?open=app.${app}`, () =>
    page.getByRole("button", { name: "See and change who can sign up" }).scrollIntoViewIfNeeded(),
  );
  await ask(page, hallkeep, "POST", `/apps/${app}/sign-up`, {
    owner: "ops@example.com",
    domains: ["northwind.example", "a.example"],
    waits: true,
  });
  await look("sign-up-on", `/apps?open=app-sign-up.${app}`, open);
  await look("sign-up-to-all", `/apps?open=app-sign-up.${app}`, async () => {
    await open();
    for (const at of [2, 1]) await page.getByLabel(`Only addresses at these domains, ${at}`, { exact: true }).fill("");
    await page.getByText("Once this is saved").scrollIntoViewIfNeeded();
  });
  // Last: what is chosen here is kept, and opens the rest of the form from then on.
  const eachOwn = async () => {
    await page.getByLabel("Each makes an organization of their own").check();
    await page.getByLabel("This app keeps its customers apart").scrollIntoViewIfNeeded();
  };
  await look("sign-up-each-own", `/apps?open=app-sign-up.${app}`, eachOwn);
});
