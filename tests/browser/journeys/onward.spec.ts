// Whoever fills in a form on the way to an app comes to the app. Browsers hold the page's policy against every
// address that the answer to a form leads to, and stop at the app's without a word, so only they can tell. The
// names of these tests stand in crates/hallkeep/tests/forms.rs, beside each address that takes a form.

import type { Page } from "@playwright/test";
import { App, anotherOrganization, everybodyFromElsewhere } from "../app.ts";
import { ask, held } from "../console.ts";
import { expect, type Hallkeep, setUp, test } from "../hallkeep.ts";
import { digitsOf } from "../post.ts";
import { SamlApp } from "../saml-app.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";
const ACCESS = ["--app", "wiki", "--person", ROBIN];

/** By keyboard: in WebKit Playwright's mouse lands elsewhere than where it is aimed. */
const press = (page: Page, name: string) => page.getByRole("button", { name }).press("Enter");
const follow = (page: Page, name: string) => page.getByRole("link", { name }).press("Enter");
const hello = (page: Page) => page.getByText("Hello Robin Vega, on the first page.");

/** An app that Robin may open, in an organization that asks for this. Their address is shown to be theirs. */
const begin = (hallkeep: Hallkeep, page: Page, methods: string[], secondStep = false) =>
  beginWith(() => App.add(hallkeep, "wiki"), hallkeep, page, methods, secondStep);

async function beginWith<Added>(
  add: () => Promise<Added>,
  hallkeep: Hallkeep,
  page: Page,
  methods: string[],
  secondStep = false,
): Promise<Added> {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await add();
  hallkeep.run("access", "grant", ...ACCESS);
  hallkeep.run("vouch", ROBIN, "--yes");
  const rules = JSON.stringify({ methods, second_step: secondStep });
  await hallkeep.database`UPDATE organizations SET rules = ${rules}::text::jsonb`;
  return app;
}

async function setPassword(page: Page) {
  await follow(page, "Set a password");
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press(page, "Set it");
}

/** In a browser that knows nothing of them. */
async function signInAgain(page: Page, app: { address: string }) {
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByText("Another way", { exact: true }).press("Enter");
  await follow(page, "Use your password");
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill(PASSWORD);
  await page.keyboard.press("Enter");
}

test("a password that is set on the way leads on to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["password"]);
  await page.goto(app.address);
  await setPassword(page);
  await expect(hello(page)).toBeVisible();
});

test("a password leads on to the app, and going back sends nothing again", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["password"]);
  await page.goto(app.address);
  await setPassword(page);
  await expect(hello(page)).toBeVisible();
  await signInAgain(page, app);
  await expect(hello(page)).toBeVisible();

  // The page in between is not among the pages to go back to.
  let sent = 0;
  page.on("request", (request) => {
    if (request.method() === "POST") sent += 1;
  });
  await page.goBack();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Sign in with your password");
  expect(sent).toBe(0);
});

/** Gives the key of the app that shows the digits, and one of the recovery codes. */
async function setSecondStep(page: Page): Promise<[string, string]> {
  await follow(page, "Set up a second step");
  await page.getByText("I cannot use the picture").press("Enter");
  const key = await page.locator("code.secret").innerText();
  await page.getByLabel("The six digits it shows now").fill(digitsOf(key));
  await press(page, "Turn it on");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Write these codes down");
  const code = await page.locator(".codes code").first().innerText();
  await follow(page, "I have written them down");
  return [key, code];
}

test("a second step leads on to the app, and so does a recovery code", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["password"], true);
  await page.goto(app.address);
  await setPassword(page);
  const [key, code] = await setSecondStep(page);
  await expect(hello(page)).toBeVisible();

  for (const typed of [digitsOf(key, 1), code]) {
    await signInAgain(page, app);
    await page.getByLabel("The six digits, or a recovery code").fill(typed);
    await page.keyboard.press("Enter");
    await expect(hello(page)).toBeVisible();
  }
});

test("a second step that is asked for later leads on to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["password"], true);
  await page.goto(app.address);
  await setPassword(page);
  const [key] = await setSecondStep(page);
  await expect(hello(page)).toBeVisible();
  // As for whoever signed in where nobody asked for one.
  await hallkeep.database`DELETE FROM session_proofs WHERE method = 'totp'`;
  await page.goto(app.address);
  await page.getByLabel("The six digits, or a recovery code").fill(digitsOf(key, 1));
  await page.keyboard.press("Enter");
  await expect(hello(page)).toBeVisible();
});

test("a code by mail leads on to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["email_code"]);
  await page.context().clearCookies();
  await page.goto(app.address);
  await page.getByText("Another way", { exact: true }).press("Enter");
  await follow(page, "Get a code by email");
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.keyboard.press("Enter");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(ROBIN));
  await page.keyboard.press("Enter");
  await expect(hello(page)).toBeVisible();
});

test("signing up leads on to the app, and the digits alone do for whoever is known", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  const signUp = `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/wiki/sign-up`;
  const on = await page.request.post(signUp, {
    headers: { origin: hallkeep.address },
    data: { owner: ROBIN },
  });
  expect(on.ok(), await on.text()).toBe(true);
  const sam = "sam@example.com";
  const asks = async (letters: number) => {
    await page.context().clearCookies();
    await page.goto(app.address);
    await follow(page, "Sign up");
    await page.getByLabel("Your email address").fill(sam);
    await page.keyboard.press("Enter");
    await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(sam, letters));
    await page.keyboard.press("Enter");
  };
  await asks(1);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("What are you called?");
  await expect(page.getByLabel("Your name")).toBeFocused();
  await page.keyboard.type("Sam Ito");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
  await asks(2);
  await expect(page.getByText("Hello Sam Ito, on the first page.")).toBeVisible();
});

test("somebody signed in signs up as who they are, and it leads on to the app", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  const signUp = `${hallkeep.address}/api/v1/organizations/northwind-dental/apps/wiki/sign-up`;
  const on = await page.request.post(signUp, {
    headers: { origin: hallkeep.address },
    data: { owner: ROBIN },
  });
  expect(on.ok(), await on.text()).toBe(true);
  await everybodyFromElsewhere(hallkeep);
  await page.goto(app.address);
  await follow(page, "Sign up to Wiki");
  await expect(page.getByText("You are invited to Customers of Wiki, as its owner.")).toBeVisible();
  await press(page, "Sign up as Robin Vega");
  await expect(hello(page)).toBeVisible();
});

test("showing an address leads on to an app that asks for no more", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["password"]);
  await hallkeep.database`UPDATE person_emails SET verified_at = NULL`;
  await page.goto(app.address);
  await follow(page, "Show that it is yours");
  await hallkeep.database`UPDATE organizations SET rules = '{"methods": ["passkey"]}'`;
  await press(page, "Send a code to it");
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits(ROBIN));
  await page.keyboard.press("Enter");
  await expect(hello(page)).toBeVisible();
});

test("saying that an address is theirs leads on to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  // An admin takes it away and writes it again.
  for (const address of ["kim@example.com", ROBIN]) {
    await hallkeep.database`UPDATE memberships SET address = ${address}`;
  }
  await page.goto(app.address);
  await press(page, "Yes, it is mine");
  await expect(hello(page)).toBeVisible();
  expect(app.told).toMatchObject({ email: ROBIN });
});

test("going on without an address leads on to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  await hallkeep.database`UPDATE memberships SET address = 'kim@example.com'`;
  await page.goto(app.address);
  await press(page, "Not now");
  await expect(hello(page)).toBeVisible();
  expect(app.told).not.toHaveProperty("email");
});

test("asking for access leads on to an app that is open by then", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  hallkeep.run("access", "remove", ...ACCESS);
  await page.goto(app.address);
  await expect(page.getByRole("button", { name: "Ask for access" })).toBeVisible();
  hallkeep.run("access", "grant", ...ACCESS);
  await press(page, "Ask for access");
  await expect(hello(page)).toBeVisible();
});

test("whoever has to choose an organization after a password comes to the app", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["password"]);
  await page.goto(`${hallkeep.address}/ways-in`);
  await setPassword(page);
  await expect(page.getByRole("status")).toBeVisible();
  await anotherOrganization(hallkeep);
  await signInAgain(page, app);
  await follow(page, "Open it in Northwind Dental");
  await expect(hello(page)).toBeVisible();
});

test("signing out leads back to the app", async ({ hallkeep, page }) => {
  const app = await begin(hallkeep, page, ["passkey"]);
  await page.goto(app.address);
  await expect(hello(page)).toBeVisible();
  await page.goto(await app.signOut(false));
  await press(page, "Yes, sign me out");
  await follow(page, "Go back to Wiki");
  await expect(page.getByText("Bye.")).toBeVisible();
});

test("the page in between says where it goes, for whoever stays on it", async ({
  hallkeep,
  page,
}) => {
  const app = await begin(hallkeep, page, ["password"]);
  await page.goto(app.address);
  await follow(page, "Set a password");
  await page.getByLabel("Your new password").fill(PASSWORD);
  // As in a browser that lets no page go on by itself.
  await page.route("**/ways-in/password", async (route) => {
    const answer = await route.fetch({ maxRedirects: 0 });
    const body = (await answer.text()).replace(/<meta http-equiv="refresh"[^>]*>/, "");
    await route.fulfill({ response: answer, body });
  });
  await press(page, "Set it");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Going on to Wiki");
  for (const colorScheme of ["dark", "light"] as const) {
    await page.emulateMedia({ colorScheme });
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await held(page, "going-on", `${width}-${colorScheme}`, true);
    }
  }
  await follow(page, "Go on to Wiki");
  await expect(hello(page)).toBeVisible();
});

test("a password leads on to the app without a script", async ({ hallkeep, page, browser }) => {
  const app = await begin(hallkeep, page, ["password"]);
  await page.goto(`${hallkeep.address}/ways-in`);
  await setPassword(page);
  await expect(page.getByRole("status")).toBeVisible();
  const context = await browser.newContext({ javaScriptEnabled: false });
  const plain = await context.newPage();
  await signInAgain(plain, app);
  await expect(hello(plain)).toBeVisible();
  await context.close();
});

// GitHub's addresses are known beforehand, so nothing leaves this machine: the browser is stopped before it. What
// comes after a yes there is walked in crates/hallkeep/src/outside_try.rs, with a server that can say it.
test("trying an outside login leads on to the other server, and back", async ({ hallkeep, page }) => {
  await page.context().credentials.install();
  await setUp(hallkeep, page);
  const login = await ask<{ id: string; try_address: string; return_address: string }>(
    page,
    hallkeep,
    "POST",
    "/outside-logins",
    { kind: "github" },
  );
  await page.goto(login.try_address);
  await expect(page.getByText("The client ID or the secret is not here yet.")).toBeVisible();
  const both = { client_id: "hallkeep", client_secret: "a-secret-of-theirs" };
  await ask(page, hallkeep, "PATCH", `/outside-logins/${login.id}`, both);

  const left: URL[] = [];
  await page.route("https://github.com/**", async (route) => {
    const there = new URL(route.request().url());
    left.push(there);
    const back = new URL(there.searchParams.get("redirect_uri") ?? "");
    back.searchParams.set("error", "access_denied");
    back.searchParams.set("state", there.searchParams.get("state") ?? "");
    const body = `<a href="${back.href.replaceAll("&", "&amp;")}">Cancel</a>`;
    await route.fulfill({ contentType: "text/html", body });
  });
  await page.goto(login.try_address);
  await expect(page.getByText(login.return_address)).toBeVisible();
  const look = async (name: string) => {
    for (const colorScheme of ["dark", "light"] as const) {
      await page.emulateMedia({ colorScheme });
      for (const width of [360, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await held(page, name, `${width}-${colorScheme}`, true);
      }
    }
  };
  await look("outside-try");
  await press(page, "Go on to GitHub");
  await follow(page, "Cancel");
  // Known again after another site: the browser, the person and what they had begun.
  await expect(page.getByRole("alert")).toContainText("you did not agree");
  await look("outside-tried");
  expect(left.map((one) => one.pathname)).toEqual(["/login/oauth/authorize"]);
  expect(left[0]?.searchParams.get("redirect_uri")).toBe(login.return_address);

  // It is over, whoever opens that address once more.
  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Nothing came of it");
  await expect(page.getByText("This sign-in is over")).toBeVisible();

  // Turned on, somebody who is not signed in leaves by a link, and is told what they said there. Only SQL turns one on
  // yet. What comes after a yes is walked in crates/hallkeep/src/outside_coming.rs.
  await hallkeep.database`UPDATE outside_logins SET disabled_at = NULL`;
  // Playwright holds no request that a redirect leads to, and this one would leave the machine. So a page of the
  // test's own goes on in the place of our 303.
  await page.route(`${hallkeep.address}/outside/go/**`, async (route) => {
    const answer = await route.fetch({ maxRedirects: 0 });
    expect(answer.status()).toBe(303);
    const { location, ...headers } = answer.headers();
    const body = `<meta http-equiv="refresh" content="0;url=${location?.replaceAll("&", "&amp;")}">`;
    await route.fulfill({ status: 200, headers: { ...headers, "content-type": "text/html" }, body });
  });
  await page.context().clearCookies();
  await page.goto(`${hallkeep.address}/sign-in`);
  await look("sign-in-outside");
  await follow(page, "Go on with GitHub");
  await follow(page, "Cancel");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Nothing was sent from GitHub");
  await look("outside-not-in");
  await follow(page, "Try again");
  await follow(page, "Cancel");
  await follow(page, "Sign in another way");
  await expect(page.getByRole("button", { name: "Use your passkey" })).toBeVisible();
  expect(left).toHaveLength(3);
});

// The one page whose policy lets a form lead anywhere (ADR 0008). With the app's own address in it, Chromium
// stops where the app leads on to another host.
test("an answer by SAML goes to the app, which leads on to another host", async ({
  hallkeep,
  page,
}) => {
  const add = () => SamlApp.add(hallkeep);
  const app = await beginWith(add, hallkeep, page, ["password"]);
  await page.goto(app.address);
  await setPassword(page);
  await expect(hello(page)).toBeVisible();
  await signInAgain(page, app);
  await expect(hello(page)).toBeVisible();
  expect(app.answers).toBe(2);
  // Whoever goes back does not sign in once more.
  await page.goBack();
  await expect(hello(page)).toBeHidden();
  expect(app.answers).toBe(2);

  // For whoever stays on the page, since its script did not come.
  await page.route("**/scripts/answer.js", (route) => route.abort());
  await page.goto(app.address);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Going on to Wiki");
  for (const colorScheme of ["dark", "light"] as const) {
    await page.emulateMedia({ colorScheme });
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await held(page, "going-on-by-saml", `${width}-${colorScheme}`, true);
    }
  }
  await press(page, "Go on to Wiki");
  await expect(hello(page)).toBeVisible();
  app.stop();
});

test("an answer by SAML goes to the app without a script", async ({ hallkeep, page, browser }) => {
  const add = () => SamlApp.add(hallkeep);
  const app = await beginWith(add, hallkeep, page, ["password"]);
  await page.goto(`${hallkeep.address}/ways-in`);
  await setPassword(page);
  await expect(page.getByRole("status")).toBeVisible();
  const context = await browser.newContext({ javaScriptEnabled: false });
  const plain = await context.newPage();
  await signInAgain(plain, app);
  await press(plain, "Go on to Wiki");
  await expect(hello(plain)).toBeVisible();

  // The app's own form brings none of our cookies, and they are known all the same.
  app.posts = true;
  await plain.goto(app.address);
  await press(plain, "Sign in");
  await expect(plain.getByRole("heading", { level: 1 })).toHaveText("Going on to Wiki");
  await press(plain, "Go on to Wiki");
  await expect(hello(plain)).toBeVisible();
  expect(app.answers).toBe(2);
  await context.close();
  app.stop();
});
