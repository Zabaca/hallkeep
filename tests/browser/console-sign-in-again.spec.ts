// Whoever has to sign in again in the middle of a change comes back to what they had filled in.

import type { Page } from "@playwright/test";
import { ask, beside, northwind } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const AGAIN = "Sign in again, and come back here";
const PASSWORD = "a password for the mail server";
const ELSEWHERE = "Type the password again: the server or the login beside it is another now.";
const MOVED = "The mail server was changed meanwhile. Look at it, then type the password again.";

/**
 * Answers the next changes as the API does when the sign-in is not fresh enough for them, and says
 * how often it did. Nothing of them reaches the program.
 */
async function refuse(page: Page, method: string, path: string, times = 1, after = 0) {
  const refused = { times: 0 };
  let through = after;
  await page.route(`**/api/v1/organizations/*${path}`, async (route) => {
    if (route.request().method() !== method || refused.times === times) return route.fallback();
    if (through > 0) {
      through -= 1;
      return route.fallback();
    }
    refused.times += 1;
    await route.fulfill({
      status: 403,
      contentType: "application/problem+json",
      json: {
        code: "sign_in_again",
        title: "This takes a sign-in from the last minutes",
        detail:
          "This is a change that takes a sign-in from the last 15 minutes. Nothing was changed.",
        fix: "Sign in again, then make the change once more.",
      },
    });
  });
  return refused;
}

/** Presses the button under the refusal, signs in, and comes back to where one was. */
async function signInAndBack(page: Page) {
  const there = page.url();
  await page.getByRole("button", { name: AGAIN }).click();
  await expect(page).toHaveURL(/\/sign-in\?request=/);
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveURL(there);
}

/** A change through the API, on top of what is there: by somebody else, as this page sees it. */
async function meanwhile(page: Page, hallkeep: Hallkeep, change: object) {
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/mail`;
  const headers = { origin: hallkeep.address };
  const is = await page.request.get(at, { headers });
  const version = is.headers()["etag"] ?? "";
  const answer = await page.request.fetch(at, {
    method: "PATCH",
    headers: { ...headers, "if-match": version },
    data: change,
  });
  expect(answer.ok(), await answer.text()).toBe(true);
}

const kept = (page: Page) => page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));

/** The bodies of the changes of the mail server that were sent. */
function sent(page: Page) {
  const bodies: Record<string, unknown>[] = [];
  page.on("request", (one) => {
    if (one.method() === "PATCH" && one.url().endsWith("/mail")) bodies.push(one.postDataJSON());
  });
  return bodies;
}

const mail = {
  host: (page: Page) => page.getByLabel("Which mail server?"),
  login: (page: Page) => page.getByLabel("What does it know Hallkeep by?"),
  password: (page: Page) => page.getByLabel("Password of that login"),
  sender: (page: Page) => page.getByLabel("Which address do letters come from?"),
  from: (page: Page) => page.getByLabel("Name they come from"),
  port: (page: Page) => page.getByLabel("Port"),
  security: (page: Page) => page.getByLabel("Security on the way"),
};

const save = (page: Page) => page.getByRole("button", { name: "Save" }).click();

/** An organization with a mail server of its own, and its form open. */
async function withServer(page: Page, hallkeep: Hallkeep) {
  const { home } = await northwind(hallkeep, page);
  const at = `${home}/settings?open=setting.mail`;
  await page.goto(at);
  await mail.host(page).fill("smtp.example.com");
  await mail.sender(page).fill("login@example.com");
  await mail.login(page).fill("hallkeep");
  await mail.password(page).fill(PASSWORD);
  await save(page);
  await expect(page.getByRole("button", { name: "Remove your mail server" })).toBeVisible();
  await expect(mail.password(page)).toHaveValue("");
  return { home, at };
}

test("the mail server's form is there after signing in again, but for the password", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings?open=setting.mail`);
  await mail.host(page).fill("smtp.example.com");
  await mail.sender(page).fill("login@example.com");
  await mail.login(page).fill("hallkeep");
  await mail.password(page).fill(PASSWORD);
  await mail.from(page).fill("Northwind Dental");
  // Chosen after the password, in one's own hand: the password stays.
  await page.getByText("Advanced").click();
  await mail.security(page).selectOption("starttls");
  await mail.port(page).fill("2525");
  const refused = await refuse(page, "PATCH", "/mail");
  await save(page);
  await expect(beside(page)).toContainText("You come back to this page.");
  expect(refused.times).toBe(1);
  expect(await kept(page)).not.toContain(PASSWORD);

  await signInAndBack(page);
  await expect(mail.host(page)).toHaveValue("smtp.example.com");
  await expect(mail.sender(page)).toHaveValue("login@example.com");
  await expect(mail.login(page)).toHaveValue("hallkeep");
  await expect(mail.from(page)).toHaveValue("Northwind Dental");
  // What is folded away is open, or it would seem to be gone.
  await expect(mail.security(page)).toBeVisible();
  await expect(mail.security(page)).toHaveValue("starttls");
  await expect(mail.port(page)).toHaveValue("2525");
  await expect(mail.password(page)).toHaveValue("");
  await expect(beside(page)).toContainText(
    "Type the password again: it is not kept in the browser.",
  );

  // Without it nothing goes: a server with a login and no password would take no letter.
  const bodies = sent(page);
  await save(page);
  await expect(mail.password(page)).toBeFocused();
  await expect(mail.password(page)).toHaveAttribute("aria-invalid", "true");
  expect(bodies).toEqual([]);

  await mail.password(page).fill(PASSWORD);
  await save(page);
  await expect(page.getByRole("button", { name: "Remove your mail server" })).toBeVisible();
  expect(bodies).toEqual([
    {
      host: "smtp.example.com",
      sender: "login@example.com",
      login: "hallkeep",
      password: PASSWORD,
      sender_name: "Northwind Dental",
      security: "starttls",
      port: 2525,
    },
  ]);
  await expect(mail.password(page)).toHaveValue("");
  await expect(beside(page)).not.toContainText("Type the password again");
});

test("a port that is emptied is the usual one", async ({ hallkeep, device: _, page }) => {
  await withServer(page, hallkeep);
  await page.getByText("Advanced").click();
  await mail.port(page).fill("2525");
  await mail.password(page).fill(PASSWORD);
  await save(page);
  await expect(page.getByText("Saved")).toBeVisible();
  await mail.port(page).fill("");
  await mail.password(page).fill(PASSWORD);
  await save(page);
  await expect(mail.port(page)).toHaveValue("465");
});

test("two admins at the mail form lose nothing, and a password goes to no other server", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withServer(page, hallkeep);

  // Each their own setting: both stay.
  await mail.from(page).fill("Front desk");
  await meanwhile(page, hallkeep, { sender: "post@example.com" });
  await save(page);
  await expect(mail.sender(page)).toHaveValue("post@example.com");
  await expect(mail.from(page)).toHaveValue("Front desk");
  await expect(page.getByText("Saved")).toBeVisible();

  // The same one: both are shown.
  await mail.from(page).fill("Reception");
  await meanwhile(page, hallkeep, { sender_name: "Bookkeeping" });
  await save(page);
  await expect(page.getByText("Someone changed this while you were at it")).toBeVisible();
  await expect(beside(page)).toContainText("Bookkeeping");
  await expect(page.getByRole("textbox", { name: "Name they come from" })).toHaveValue("Reception");
  await page.getByRole("button", { name: "Put it back as it was" }).click();

  // A password that was typed beside one server is not sent to another.
  await mail.password(page).fill("another password");
  await meanwhile(page, hallkeep, { host: "mail.example.com", password: PASSWORD });
  await save(page);
  await expect(beside(page)).toContainText("The mail server was changed meanwhile.");
  await expect(mail.password(page)).toHaveValue("");
  await expect(mail.host(page)).toHaveValue("mail.example.com");
  const is = await ask<{ server: { host: string } }>(page, hallkeep, "GET", "/mail");
  expect(is.server.host).toBe("mail.example.com");
});

test("a password goes to no other server when theirs is taken", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withServer(page, hallkeep);
  await mail.host(page).fill("smtp.b.example.com");
  await mail.password(page).fill("password of b");
  await refuse(page, "PATCH", "/mail");
  await save(page);
  await page.getByRole("button", { name: AGAIN }).waitFor();
  await meanwhile(page, hallkeep, { host: "smtp.c.example.com", password: "password of c" });
  const bodies = sent(page);
  await signInAndBack(page);
  await mail.password(page).fill("password of b");
  await save(page);
  await page.getByRole("button", { name: "Use theirs" }).click();
  await expect(mail.host(page)).toHaveValue("smtp.c.example.com");
  expect(bodies).toEqual([]);
  await expect(mail.password(page)).toHaveValue("");
  await save(page);
  await expect(beside(page)).toContainText(MOVED);
  expect(bodies).toEqual([]);

  // Nor to one that is written over it by hand afterwards.
  await mail.password(page).fill("password of c");
  await mail.host(page).fill("smtp.d.example.com");
  await save(page);
  await expect(beside(page)).toContainText(ELSEWHERE);
  await expect(mail.password(page)).toHaveValue("");
  await mail.password(page).fill("password of d");
  await mail.login(page).fill("somebody");
  await save(page);
  await expect(beside(page)).toContainText(ELSEWHERE);
  expect(bodies).toEqual([]);
});

test("a password typed after another one, for another host, does not take the first with it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withServer(page, hallkeep);
  const bodies = sent(page);
  await mail.host(page).fill("smtp.c.example.com");
  await mail.password(page).click();
  await page.keyboard.type("password of c");
  await mail.host(page).fill("smtp.d.example.com");
  // Gone before anybody types in it again, and it says why.
  await expect(mail.password(page)).toHaveValue("");
  await expect(beside(page)).toContainText(ELSEWHERE);
  await mail.password(page).click();
  await page.keyboard.type("password of d");
  await save(page);
  await expect.poll(() => bodies.length).toBe(1);
  expect(JSON.stringify(bodies)).not.toContain("password of c");
});

test("a password typed after another one, for another login, does not take the first with it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withServer(page, hallkeep);
  const bodies = sent(page);
  await mail.login(page).fill("first");
  await mail.password(page).click();
  await page.keyboard.type("password of the first");
  await mail.login(page).fill("second");
  await expect(mail.password(page)).toHaveValue("");
  await expect(beside(page)).toContainText(ELSEWHERE);
  await mail.password(page).click();
  await page.keyboard.type("password of the second");
  await save(page);
  await expect.poll(() => bodies.length).toBe(1);
  expect(JSON.stringify(bodies)).not.toContain("password of the first");
});

test("whatever is taken from somebody else, the password is typed again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withServer(page, hallkeep);
  await page.getByText("Advanced").click();
  await mail.port(page).fill("2525");
  await refuse(page, "PATCH", "/mail");
  await mail.password(page).fill(PASSWORD);
  await save(page);
  await page.getByRole("button", { name: AGAIN }).waitFor();
  await meanwhile(page, hallkeep, { port: 587, password: PASSWORD });
  await signInAndBack(page);

  // Theirs is taken for the port alone, which by one's own hand would not matter.
  await mail.password(page).fill(PASSWORD);
  await page.getByRole("button", { name: "Use theirs" }).click();
  await expect(mail.password(page)).toHaveValue("");
  await expect(beside(page)).toContainText(MOVED);

  // And something newer that only shows when Save is pressed.
  const bodies = sent(page);
  await mail.from(page).fill("Front desk");
  await mail.password(page).fill(PASSWORD);
  await meanwhile(page, hallkeep, { security: "starttls", password: PASSWORD });
  await save(page);
  await expect(beside(page)).toContainText(MOVED);
  await expect(mail.password(page)).toHaveValue("");
  await expect(mail.security(page)).toHaveValue("starttls");
  // The one try with the old version, which the program does not take.
  expect(bodies).toHaveLength(1);
});

test("a test address is there after signing in again", async ({ hallkeep, device: _, page }) => {
  await withServer(page, hallkeep);
  await page.getByLabel("Send it to").fill("robin@example.com");
  // The program asks for no fresh sign-in here: what is tried is that the page is loaded anew.
  await refuse(page, "POST", "/mail/test");
  await page.getByRole("button", { name: "Send a test letter" }).click();
  await signInAndBack(page);
  await expect(page.getByLabel("Send it to")).toHaveValue("robin@example.com");
});

test("a name and a role that were chosen are there after signing in again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=person.${people.get("Ana Duarte")}`);
  await page.getByText("Advanced").click();
  await page.getByLabel("What they are called").fill("Ana D.");
  await page.getByLabel("Give a role").selectOption("admin");
  await refuse(page, "POST", "/people/*/roles");
  await page.getByRole("button", { name: "Give the admin role" }).click();

  await signInAndBack(page);
  await expect(page.getByLabel("What they are called")).toHaveValue("Ana D.");
  // Not the least of the roles, which is offered where nothing was chosen.
  await expect(page.getByLabel("Give a role")).toHaveValue("admin");
  await page.getByRole("button", { name: "Give the admin role" }).click();
  await expect(page.getByRole("button", { name: "Take the admin role" })).toBeVisible();
});

const addForm = async (page: Page, hallkeep: Hallkeep) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  return page.getByLabel("Email address");
};

const invited = async (page: Page, hallkeep: Hallkeep) => {
  const all = await ask<{ items: { address: string; role: string }[] }>(
    page,
    hallkeep,
    "GET",
    "/invitations",
  );
  return all.items.map((one) => `${one.address} ${one.role}`).sort();
};

const THREE = "noor@example.com\nliv@example.com\nomar@example.com";

test("many who were to be invited as admins are all still there", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const addresses = await addForm(page, hallkeep);
  await addresses.fill(THREE);
  await page.getByText("Advanced").click();
  await page.getByLabel("Role in Hallkeep").selectOption("admin");
  await refuse(page, "POST", "/invitations");
  await page.getByRole("button", { name: /^(Send|Make) 3 / }).click();

  await signInAndBack(page);
  await expect(addresses).toHaveValue(THREE);
  await expect(page.getByLabel("Role in Hallkeep")).toHaveValue("admin");
  expect(await invited(page, hallkeep)).toEqual([]);
});

test("what of a long list did not go before the sign-in ran out waits for the next one", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const addresses = await addForm(page, hallkeep);
  await addresses.fill(THREE);
  await page.getByText("Advanced").click();
  await page.getByLabel("Role in Hallkeep").selectOption("admin");
  await refuse(page, "POST", "/invitations", 1, 1);
  await page.getByRole("button", { name: /^(Send|Make) 3 / }).click();
  await expect(page.getByRole("heading", { name: /1 of 3/ })).toBeVisible();
  await signInAndBack(page);
  await expect(addresses).toHaveValue("liv@example.com\nomar@example.com");
  await expect(page.getByLabel("Role in Hallkeep")).toHaveValue("admin");
  await page.getByRole("button", { name: /^(Send|Make) 2 / }).click();
  await expect.poll(() => invited(page, hallkeep)).toHaveLength(3);
});

test("what is folded away on a group's and an app's page is open again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, groups, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/groups?open=group.${groups.get("front-desk")}`);
  await page.getByText("Advanced").click();
  await page.getByLabel("What people call it").fill("Reception");
  await refuse(page, "PATCH", "/groups/*");
  await save(page);
  await signInAndBack(page);
  // Seen, and not only there: a folded part keeps its fields all the same.
  await expect(page.getByLabel("What people call it")).toBeVisible();
  await expect(page.getByLabel("What people call it")).toHaveValue("Reception");

  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await page.getByText("Advanced", { exact: true }).click();
  await page.getByLabel("What people call it").fill("Team wiki");
  await refuse(page, "PATCH", "/apps/*");
  await save(page);
  await signInAndBack(page);
  await expect(page.getByLabel("What people call it")).toBeVisible();
  await expect(page.getByLabel("What people call it")).toHaveValue("Team wiki");
});

test("the rules that were ticked are there after signing in again", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings?open=setting.signin`);
  await page.getByRole("checkbox", { name: /A code by mail/ }).check();
  await refuse(page, "PATCH", "/rules");
  await save(page);
  await signInAndBack(page);
  await expect(page.getByRole("checkbox", { name: /A code by mail/ })).toBeChecked();
  await expect(beside(page)).toContainText("Not saved yet");
  await save(page);
  await expect(beside(page).getByText("Saved", { exact: true })).toBeVisible();
});
