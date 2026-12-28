// What goes wrong on the way of a journey: an answer that is lost, a press made twice on a slow line,
// two tabs, two admins, and the browser's back.

import type { Page, Route } from "@playwright/test";
import { ask, beside, northwind, title } from "./console.ts";
import { expect, setUp, test } from "./hallkeep.ts";

/** The next request of this kind reaches the program, and its answer never reaches the page. */
async function losesTheAnswer(page: Page, path: string | RegExp, method = "POST") {
  let done = false;
  await page.route(path, async (route: Route) => {
    if (done || route.request().method() !== method) return route.fallback();
    done = true;
    // With the answer go the cookies that it would have set.
    const before = await page.context().cookies();
    await route.fetch();
    await page.context().clearCookies();
    await page.context().addCookies(before);
    await route.abort("connectionreset");
  });
}

const trouble = (page: Page) => page.getByRole("alert");

test("setup whose last answer is lost leads to signing in, and not to setting up again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await page.goto(await hallkeep.setupLink());
  await page.getByLabel("Your organization's name").fill("Northwind Dental");
  await page.getByLabel("Your name").fill("Robin Vega");
  await page.getByLabel("Your email address").fill("robin@example.com");
  await losesTheAnswer(page, /\/finish$/);
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await expect(trouble(page)).toContainText("your new passkey work already");
  await expect(trouble(page)).not.toContainText("Nothing was done");
  await trouble(page).getByRole("link", { name: "Sign in" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
});

test("a new passkey whose answer is lost is looked for, on joining and on adding one", async ({
  hallkeep,
  device,
  page,
}) => {
  await setUp(hallkeep, page);
  hallkeep.manage();
  hallkeep.run("person", "invite", "lena@example.com");
  // Somebody else, at a device that has none of Robin's passkeys.
  await page.context().clearCookies();
  await device.forgetAll();
  await page.goto(await hallkeep.mailbox.invitation("lena@example.com"));
  await page.getByLabel("Your name").fill("Lena Ortiz");
  await losesTheAnswer(page, /\/finish$/);
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await trouble(page).getByRole("link", { name: "Sign in" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/apps`);

  // A second passkey, where the first one is out of reach.
  await device.forgetAll();
  await page.goto(`${hallkeep.address}/passkeys/new`);
  await page.getByLabel("What to call it").fill("Phone");
  await losesTheAnswer(page, /\/finish$/);
  await page.getByRole("button", { name: "Make a passkey" }).click();
  await trouble(page).getByRole("link", { name: "See your passkeys" }).click();
  // The new way ended the sign-in that added it, and its successor was in the answer that was lost.
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("You have two ways to sign in");
});

test("a press made again while the line is slow sends one change", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(60_000);
  const { home, people } = await northwind(hallkeep, page);
  const changes: string[] = [];
  await page.route("**/api/**", async (route) => {
    const request = route.request();
    if (request.method() !== "GET") changes.push(new URL(request.url()).pathname);
    await new Promise((done) => setTimeout(done, 1000));
    await route.continue();
  });
  const twice = async (name: string, came: string) => {
    const button = page.getByRole("button", { name });
    await button.click();
    // Again, by the mouse and by the keyboard, as whoever sees nothing happen does.
    await button.click({ force: true, timeout: 500 }).catch(() => {});
    await button.press("Enter", { timeout: 500 }).catch(() => {});
    await expect(page.getByText(came).first()).toBeVisible({ timeout: 15_000 });
    return changes.splice(0).map((path) => path.split("/").at(-1));
  };

  await page.goto(`${home}/people?open=new-person`);
  await page.getByLabel("Email address").fill("lena@example.com");
  expect(await twice("Send the invitation", "lena@example.com is invited")).toEqual(["invitations"]);
  await page.goto(`${home}/apps?open=new-app.any`);
  await page.getByLabel("What is it called?").fill("Metrics");
  await page.getByLabel("Its address").fill("https://metrics.example.com");
  await page.getByLabel("Yes", { exact: true }).check();
  const added = "Metrics is added. Now connect it.";
  expect(await twice("Add the app", added)).toEqual(["apps", "access"]);
  await page.goto(`${home}/people?open=leaving.${people.get("Ana Duarte")}`);
  const out = "They can no longer sign in";
  expect(await twice("Yes, end Ana Duarte's membership", out)).toHaveLength(1);
});

test("whoever ends a membership that has ended meanwhile reads the report", async ({
  hallkeep,
  device: _,
  page,
  context,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const leaving = `${home}/people?open=leaving.${people.get("Ana Duarte")}`;
  const other = await context.newPage();
  await page.goto(leaving);
  await other.goto(leaving);
  const yes = "Yes, end Ana Duarte's membership";
  await expect(other.getByRole("button", { name: yes })).toBeVisible();
  await page.getByRole("button", { name: yes }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Ana Duarte is out");

  await other.getByRole("button", { name: yes }).click();
  await expect(beside(other).getByRole("heading", { level: 1 })).toHaveText("Ana Duarte is out");
  await expect(beside(other)).not.toContainText("There is no such person");
});

test("a membership that ended is not asked about again when the person cannot be read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await page.goto(`${home}/people?open=leaving.${ana}`);
  const yes = page.getByRole("button", { name: "Yes, end Ana Duarte's membership" });
  await expect(yes).toBeVisible();
  // The end is answered, and the first read after it is not.
  let ended = false;
  let failed = false;
  await page.route(`**/people/${ana}`, async (route) => {
    const method = route.request().method();
    if (method === "DELETE") ended = true;
    else if (ended && !failed) {
      failed = true;
      return route.abort("connectionreset");
    }
    return route.fallback();
  });
  await yes.click();
  await expect(beside(page)).toContainText("Ana Duarte is out");
  await expect(yes).toHaveCount(0);
  expect(failed).toBe(true);
});

test("after signing out, the browser's back shows nothing of whoever was signed in", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people`);
  await expect(title(page)).toHaveText("7 people");
  await page.goto(`${hallkeep.address}/apps`);
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("status")).toContainText("You are signed out");
  for (let back = 0; back < 3; back++) {
    await page.goBack();
    await expect(page.locator("body")).not.toContainText("Ana Duarte");
    await expect(page.locator("body")).not.toContainText("You are signed in as");
  }
});
