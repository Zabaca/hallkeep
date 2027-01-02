// Adding an app that Hallkeep knows: find it, give its address, put what stands there into it.

import type { Page } from "@playwright/test";
import { ask, beside, held as sound, northwind, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";
import { byKeyboard } from "./keyboard.ts";

test.use({ permissions: ["clipboard-read", "clipboard-write"] });

interface Made {
  name: string;
  title: string;
  grants: number;
  launch_address: string | null;
  oidc: { redirect_addresses: string[]; groups_in_id_token: boolean; offline_access: boolean };
  settings: { client_id: string };
}

const rows = (page: Page) => page.getByRole("list", { name: "Apps that can be added" }).getByRole("listitem");
const find = (page: Page) => page.getByLabel("Which app is it?");
/** The list has come, and what was typed names one of it: before that, Enter rightly does nothing. */
const oneFound = (page: Page) =>
  expect(page.getByRole("status").filter({ hasText: "that Hallkeep knows" })).toHaveText(
    "1 app that Hallkeep knows",
  );
const settings = (page: Page, app: string) => page.getByRole("list", { name: `What to put into ${app}` });
const setting = (page: Page, app: string, field: string) =>
  settings(page, app)
    .getByRole("listitem")
    .filter({ has: page.locator(".put-field code", { hasText: new RegExp(`^${field}$`) }) });

async function copy(page: Page, what: string): Promise<string> {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
}

test("an app is found by typing, added with its address, and what to put where is copied", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await expect(title(page)).toHaveText("Add an app");
  // Any app stands first, and those that cannot be added say why and are not buttons.
  await expect(rows(page).first().getByRole("button")).toContainText("Any app with OpenID Connect");
  const microsoft = rows(page).filter({ hasText: "Microsoft 365" });
  await expect(microsoft).toContainText("Cannot be added yet.");
  await expect(microsoft.getByRole("button")).toHaveCount(0);
  await expect(rows(page).filter({ hasText: "Slack" }).getByRole("button")).toContainText("Needs a paid plan");

  await find(page).fill("immi");
  await expect(rows(page)).toHaveCount(3);
  await oneFound(page);
  await find(page).press("Enter");
  await expect(title(page)).toHaveText("Add Immich");
  await expect(page.getByText(/^Filled in for you: the name Immich, the way back to /)).toBeVisible();

  // Nothing given: said at the field, with where to find it.
  await page.getByRole("button", { name: "Add Immich" }).click();
  await expect(page.getByLabel("Immich's address")).toBeFocused();
  await expect(page.getByText("Immich's address is not given.")).toBeVisible();

  await page.getByRole("button", { name: "Choose another app" }).click();
  await find(page).fill("grafana");
  await rows(page).getByRole("button", { name: /Grafana/ }).click();
  await page.getByLabel("Grafana's address").fill("metrics.example.com");
  // The one that northwind has is called so already: the name is under Advanced, which opens.
  await page.getByRole("button", { name: "Add Grafana" }).click();
  await expect(page.getByLabel("What it is called")).toBeFocused();
  await expect(page.getByText("Another app is called this already.")).toBeVisible();
  await page.getByLabel("What it is called").fill("Metrics");
  await page.getByRole("button", { name: "Add Grafana" }).click();

  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Metrics");
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/metrics");
  expect(made).toMatchObject({
    launch_address: "https://metrics.example.com",
    grants: 1,
    oidc: {
      redirect_addresses: ["https://metrics.example.com/login/generic_oauth"],
      groups_in_id_token: true,
      offline_access: true,
    },
  });
  // In the order in which Grafana asks, each with its button.
  await expect(settings(page, "Grafana").getByRole("listitem").first()).toContainText("root_url");
  expect(await copy(page, "root_url")).toBe("https://metrics.example.com");
  expect(await copy(page, "client_id")).toBe(made.settings.client_id);
  const secret = await copy(page, "client_secret");
  expect(secret).toMatch(/^hk_app_/);
  expect(await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]))).not.toContain(secret);

  await page.getByRole("button", { name: "I have saved it" }).click();
  await expect(setting(page, "Grafana", "client_secret")).toContainText("is not shown again");
  await expect(page.locator("body")).not.toContainText(secret);
  expect(await copy(page, "root_url")).toBe("https://metrics.example.com");
  // Loaded again on the same visit, it still says what goes where.
  await page.reload();
  await expect(settings(page, "Grafana")).toBeVisible();
  // With its address corrected, the list would say the old one: it gives way to the usual settings.
  await ask(page, hallkeep, "PATCH", "/apps/metrics", {
    launch_address: "https://graphs.example.com",
    oidc: { redirect_addresses: ["https://graphs.example.com/login/generic_oauth"] },
  });
  await page.reload();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Metrics");
  await expect(page.locator('dl[aria-label="Issuer address"]')).toBeVisible();
  await expect(settings(page, "Grafana")).toHaveCount(0);
});

test("Enter before the list of apps has come is done when it is here", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  let come = () => {};
  let held = new Promise<void>((resolve) => {
    come = resolve;
  });
  await page.route("**/api/v1/organizations/*/templates", async (route) => {
    await held;
    await route.continue();
  });
  const kept = page.getByRole("status").filter({ hasText: "as soon as the list of apps is here" });
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("grafana");
  await find(page).press("Enter");
  await expect(kept).toBeVisible();
  await expect(title(page)).toHaveText("Add an app");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await sound(page, "picker-kept", "360-dark");
  come();
  await expect(title(page)).toHaveText("Add Grafana");

  // Typed on after the press, it was of what stood there then.
  held = new Promise<void>((resolve) => {
    come = resolve;
  });
  await page.goto(`${home}/apps?open=new-app`);
  await page.reload();
  await find(page).fill("grafana");
  await find(page).press("Enter");
  await expect(kept).toBeVisible();
  await find(page).fill("immi");
  await expect(kept).toHaveCount(0);
  come();
  await oneFound(page);
  await expect(title(page)).toHaveText("Add an app");
});

test("Enter does nothing on an app that cannot be added", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("Microsoft 365");
  await expect(rows(page)).toHaveCount(3);
  await find(page).press("Enter");
  await expect(page).toHaveURL(`${home}/apps?open=new-app`);
  await expect(rows(page).filter({ hasText: "Microsoft 365" }).getByRole("button")).toHaveCount(0);
});

test("what is done in an app last is still said to whoever comes back in another tab", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.github`);
  await expect(title(page)).toHaveText("Add GitHub");
  const last = beside(page).getByRole("region", { name: "3. Once GitHub is added here" });
  await expect(last).toContainText("it removes the members who have not");
  const first = beside(page).getByRole("region", { name: "1. Put these into GitHub" });
  await expect(first).not.toContainText("comes last");
});

const workspace = (page: Page) => page.getByLabel("Your workspace's name in its address");

test("what goes into an app that trusts a certificate stands first, and what was typed is kept", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("slack");
  await oneFound(page);
  await find(page).press("Enter");
  await expect(title(page)).toHaveText("Add Slack");
  const add = beside(page);
  await expect(add.locator("ul.before")).toContainText("Single sign-on there is paid for: Business+");
  // The order on the page: what has to be so, what goes into Slack, and only then what is filled in here.
  await expect(add.getByRole("heading", { level: 2 })).toHaveText([
    "Before you start",
    "1. Put these into Slack",
    "2. Add Slack here",
    "3. Once Slack is added here",
  ]);
  const certificate = setting(page, "Slack", "x.509 Certificate");
  await expect(certificate).toContainText("Not there yet");
  await expect(certificate.getByRole("button")).toHaveCount(0);
  await page.getByRole("button", { name: "Make the certificate" }).click();
  await expect(page.getByText("The certificate is made.")).toBeFocused();
  await expect(page.getByRole("button", { name: "Make the certificate" })).toHaveCount(0);
  const login = await ask<{ sign_in_address: string; keys: { certificate: { pem: string } }[] }>(
    page,
    hallkeep,
    "GET",
    "/saml",
  );
  expect(login.keys).toHaveLength(1);
  expect(await copy(page, "x.509 Certificate")).toBe(login.keys[0]!.certificate.pem);
  expect(await copy(page, "SAML 2.0 Endpoint URL")).toBe(login.sign_in_address);

  // Nothing is tried there before it is here, and what is done last there is not said yet.
  const there = add.getByRole("region", { name: "1. Put these into Slack" });
  await expect(there).toContainText("Until Slack is added here, step 2, every sign-in from it is refused");
  await expect(there).not.toContainText("comes last");
  await expect(add).toContainText("Give access to whoever tries it first: until somebody may open Slack");

  // Gone to another page and loaded again, what was typed is there.
  await workspace(page).fill("northwind-dental");
  await page.goto(`${home}/people`);
  await page.goto(`${home}/apps?open=new-app.slack`);
  await expect(workspace(page)).toHaveValue("northwind-dental");

  await workspace(page).fill("northwind.example.net");
  await page.getByRole("button", { name: "Add Slack" }).click();
  await expect(workspace(page)).toBeFocused();
  await expect(page.getByText(`This does not look like what "Your workspace's name in its address" asks for.`)).toBeVisible();
  await workspace(page).fill("northwind-dental");
  await page.getByRole("button", { name: "Add Slack" }).click();
  await expect(title(page)).toHaveText("Slack");
  await expect(settings(page, "Slack")).toBeVisible();
  expect(await copy(page, "x.509 Certificate")).toBe(login.keys[0]!.certificate.pem);
  // Now it is here, so it is tried, and what waited for that is said.
  await expect(beside(page)).toContainText("Slack is added here, so it can be tried now.");
  await expect(beside(page).getByRole("heading", { name: "Last, in Slack" })).toBeVisible();
  await expect(beside(page)).toContainText("Requiring it of everybody comes last");
  await expect(beside(page)).not.toContainText("is added here, step 2");
  // How it is connected is for whoever asks.
  const connection = beside(page).getByLabel("How it is connected");
  await expect(connection).toBeHidden();
  await beside(page).locator("details.advanced > summary").click();
  const answers = connection.getByLabel("Where it takes answers, 1");
  await expect(answers).toHaveValue("https://northwind-dental.slack.com/sso/saml");
});

test("what an app says of itself in a file fills in what is asked of it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.zoom`);
  await expect(title(page)).toHaveText("Add Zoom");
  // Not a word of how it is done.
  await expect(beside(page)).not.toContainText("SAML");
  await page.getByText("Did Zoom give you a file or a link that describes it?").click();
  const read = async (pasted: string) => {
    await page.getByLabel("The file's text, or the link").fill(pasted);
    await page.getByRole("button", { name: "Fill in from it" }).click();
  };
  await page.getByRole("button", { name: "Fill in from it" }).click();
  await expect(page.getByText("Paste the file's text or the link first.")).toBeVisible();
  const file =
    '<EntityDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata" entityID="northwind-dental.zoom.us">' +
    '<SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">' +
    '<AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" ' +
    'Location="https://app.example.com/saml/acs" index="0"/></SPSSODescriptor></EntityDescriptor>';
  // What is refused is said, not only that something is.
  await read(file.replace("https://app.example.com/saml/acs", "javascript:alert(1)"));
  await expect(beside(page).getByRole("alert")).toContainText(/https/i);
  await expect(beside(page)).not.toContainText("thing is wrong with it");
  // And what is said of a file that is taken.
  const transient = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";
  await read(file.replace("<AssertionConsumerService", `<NameIDFormat>${transient}</NameIDFormat><AssertionConsumerService`));
  await expect(beside(page)).toContainText("If it asks for that, nobody gets in.");
  await expect(beside(page)).toContainText("Have Zoom ask for emailAddress or persistent");
  await read(file);
  await expect(beside(page)).not.toContainText("nobody gets in");
  await expect(beside(page)).toContainText("Look at the addresses: people are sent there, with who they are.");
  await expect(page.getByLabel("Entity ID in Zoom's metadata")).toHaveValue("northwind-dental.zoom.us");
  await expect(page.getByLabel("ACS address in Zoom's metadata")).toHaveValue("https://app.example.com/saml/acs");
  await page.getByLabel("Your vanity URL's first part").fill("northwind-dental");
  await page.getByRole("button", { name: "Add Zoom" }).click();
  await expect(title(page)).toHaveText("Zoom");
  // Added before anybody made a certificate: it was made with the app, and stands there to be copied.
  const certificate = setting(page, "Zoom", "Identity Provider Certificate");
  await expect(certificate.getByRole("button", { name: "Copy Identity Provider Certificate" })).toBeVisible();
});

test("what goes into an app says that nothing is tried there before the app is added here", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  for (const [name, called] of [
    ["slack", "Slack"],
    ["github", "GitHub"],
    ["hubspot", "HubSpot"],
    ["aws-iam-identity-center", "AWS IAM Identity Center"],
    ["atlassian", "Atlassian (Jira, Confluence and others, hosted)"],
  ]) {
    await page.goto(`${home}/apps?open=new-app.${name}`);
    await expect(title(page)).toHaveText(`Add ${called}`);
    const there = beside(page).getByRole("region", { name: `Put these into ${called}` });
    await expect(there).toContainText(`Until ${called} is added here, step 2, every sign-in from it is refused`);
    // The app's own last act waits.
    await expect(there).not.toContainText(/ACCEPT|comes last|Enforce/);
  }
});

test("what a blank is when it is left empty is said beside it", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.notion`);
  await expect(beside(page)).toContainText("Left empty, it is https://notion.com/sso/saml.");
});

test("a second app with an id is said to share it, and can be said to be another account", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await ask(page, hallkeep, "POST", "/apps", { template: "slack", blanks: { workspace: "northwind-dental" } });
  await page.goto(`${home}/apps?open=new-app.slack`);
  await workspace(page).fill("northwind-labs");
  await page.getByText("Advanced", { exact: true }).click();
  await page.getByLabel("What it is called").fill("Labs Slack");
  await page.getByRole("button", { name: "Add Slack" }).click();
  await expect(title(page)).toHaveText("Labs Slack");
  const app = beside(page);
  await expect(app).toContainText("This id is also that of");
  await expect(app).toContainText("It cannot be taken back.");
  await app.getByRole("button", { name: "It is another account" }).click();
  const said = app.getByText("Labs Slack counts as another account now");
  await expect(said).toBeFocused();
  await page.reload();
  await expect(said).toBeVisible();
  await expect(app.getByRole("button", { name: "It is another account" })).toHaveCount(0);
});

test("adding an app that trusts a certificate fits a phone and a desk, light and dark, by keyboard", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const see = async (name: string) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        await page.evaluate(() => window.scrollTo(0, 0));
        await sound(page, `certificate-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  };
  await page.goto(`${home}/apps?open=new-app.slack`);
  await expect(title(page)).toHaveText("Add Slack");
  await see("no-certificate");
  await byKeyboard(page, "adding an app with a certificate", "main");
  await page.getByRole("button", { name: "Make the certificate" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("The certificate is made.")).toBeFocused();
  await page.getByText("Show x.509 Certificate").click();
  await see("put");
  await workspace(page).focus();
  await page.keyboard.type("northwind-dental");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Slack");
  await see("added");
});

test("a name that no template has is kept for the app of any kind", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app`);
  await find(page).fill("Status page");
  await expect(page.getByText("Hallkeep does not know an app of this name.")).toBeVisible();
  await find(page).press("Enter");
  await expect(page.getByLabel("What is it called?")).toHaveValue("Status page");
});

test("what a template fills in can be changed under Advanced", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/apps?open=new-app.immich`);
  await page.getByLabel("Immich's address").fill("https://photos.example.com");
  const advanced = page.locator("details.advanced");
  await expect(advanced).toContainText("all as usual");
  await advanced.locator("summary").click();
  await expect(page.getByLabel("Send people back to")).toHaveAccessibleDescription(
    /https:\/\/photos\.example\.com\/auth\/login/,
  );
  await page.getByLabel("Send people back to").fill("https://photos.example.com/back");
  await expect(advanced).toContainText("1 not the usual");
  const groups = page.getByLabel("names groups and roles in the ID token");
  const usual = await groups.isChecked();
  await groups.click();
  await expect(advanced).toContainText("2 not the usual");
  await page.getByRole("button", { name: "Add Immich" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Immich");
  const made = await ask<Made>(page, hallkeep, "GET", "/apps/immich");
  expect(made.oidc.redirect_addresses).toEqual(["https://photos.example.com/back"]);
  expect(made.oidc.groups_in_id_token).toBe(!usual);
});

test("picking an app fits a phone and a desk, light and dark, and works by keyboard alone", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const see = async (name: string) => {
    for (const width of [360, 1440]) {
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
        await page.evaluate(() => window.scrollTo(0, 0));
        await sound(page, `pick-${name}`, `${width}-${colorScheme}`, true);
      }
    }
  };
  await page.goto(`${home}/apps?open=new-app`);
  await expect(find(page)).toBeVisible();
  await see("list");
  await byKeyboard(page, "the list of apps", "main");

  await find(page).focus();
  await page.keyboard.type("gitea");
  await oneFound(page);
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Add Gitea");
  await see("form");
  await page.getByLabel("Gitea's address").focus();
  await page.keyboard.type("git.example.com");
  await page.keyboard.press("Enter");
  await expect(settings(page, "Gitea")).toBeVisible();
  await see("put");
  await byKeyboard(page, "what to put where", "main");
});

for (const [lost, path] of [
  ["the answer to adding it", "apps"],
  ["the answer to letting somebody in", "access"],
] as const)
  test(`the client secret is seen after ${lost} was lost`, async ({ hallkeep, device: _, page }) => {
    const { home } = await northwind(hallkeep, page);
    await page.goto(`${home}/apps?open=new-app.immich`);
    await page.getByLabel("Immich's address").fill("https://photos.example.com");
    let sent = 0;
    await page.route(`**/api/v1/organizations/*/${path}`, async (route) => {
      if (route.request().method() !== "POST" || sent++ > 0) return route.continue();
      await route.fetch();
      await route.abort();
    });
    await page.getByRole("button", { name: "Add Immich" }).click();
    await expect(page.getByText("Hallkeep did not answer")).toBeVisible();
    await page.getByRole("button", { name: "Add Immich" }).click();
    await expect(title(page)).toHaveText("Immich");
    await expect(settings(page, "Immich")).toBeVisible();
    // After the first of the two nobody has it any more, and another one is made.
    if (path === "apps") {
      await page.getByRole("button", { name: "Make a new one" }).click();
      await page.getByRole("button", { name: "Yes, make a new secret" }).click();
    }
    await expect(page.getByRole("heading", { name: "Copy the client secret now" })).toBeVisible();
    await expect(beside(page).getByText(/^hk_app_[\w-]{20,}$/)).toBeVisible();
  });
