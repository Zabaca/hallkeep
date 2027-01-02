import type { Page } from "@playwright/test";
import { ask, beside, held, listTitle, northwind, pictures, title } from "./console.ts";
import { Device } from "./device.ts";
import { expect, Hallkeep, setUp, test } from "./hallkeep.ts";
import { Mailbox } from "./post.ts";

/** With SHOTS=1, what is on the screen now at both widths, light and dark, held to the rules. */
async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1440, height: 900 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      // As tall as the page, or what stays at the bottom of the window covers the middle of it.
      const height = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(height, width === 360 ? 780 : 900) });
      await held(page, name, `${width}-${colorScheme}`);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

test("the settings say what is not the usual, and what a change does", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings`);
  await expect(title(page)).toHaveText("Everything here is as usual");
  const list = page.getByRole("list", { name: "Settings" });
  await expect(list.getByRole("button")).toHaveCount(9);
  await expect(list).toContainText("With a passkey or a password, and a second step");
  await shown(page, "walk-settings");

  // Nobody shuts themselves out: whoever signed in with a passkey cannot take passkeys away.
  await list.getByRole("button", { name: /How people sign in/ }).click();
  await page.getByRole("checkbox", { name: /A passkey/ }).uncheck();
  // The program says what Save would be refused with, before it is pressed.
  await expect(beside(page)).toContainText("You would shut yourself out. Nothing was changed.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("These rules ask for a password");
  await expect(beside(page)).toContainText("then save again");
  await expect(beside(page)).toContainText("You would shut yourself out. Nothing was changed.");
  await shown(page, "walk-refused");
  await page.getByRole("checkbox", { name: /A passkey/ }).check();
  // Counted by the program: all but the owner joined only now.
  await page.getByRole("checkbox", { name: /A password/ }).uncheck();
  await expect(beside(page)).toContainText("Of those counted, nobody has to set anything up");
  await expect(beside(page)).toContainText(
    /\d people who joined in the last seven days are not counted here\./,
  );
  await shown(page, "walk-counted");
  await page.getByRole("checkbox", { name: /A password/ }).check();
  await page.getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect(beside(page)).toContainText("People can also sign in with a code by mail.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(listTitle(page)).toHaveText("1 setting is not the usual");

  await list.getByRole("button", { name: /How long a sign-in lasts/ }).click();
  await page.getByLabel("Sign in again after at most").fill("1");
  await expect(beside(page)).toContainText("whoever signed in more than 24 hours ago");
  await shown(page, "walk-lasting");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("For 24 hours at most, or until 24 hours without use");
  await expect(listTitle(page)).toHaveText("2 settings are not the usual");

  await list.getByRole("button", { name: /Mail/ }).click();
  await page.getByLabel("Which mail server?").fill("localhost");
  await page.getByLabel("Which address do letters come from?").fill("login@example.com");
  await page.getByLabel("What does it know Hallkeep by?").fill("hallkeep");
  await page.getByLabel("Password of that login").fill("a password for the mail server");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Through localhost");
  // A mail server of their own is nothing unusual.
  await expect(listTitle(page)).toHaveText("2 settings are not the usual");
  // The password was sent once and is kept nowhere.
  await expect(page.getByLabel("Password of that login")).toHaveValue("");
  const kept = await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));
  expect(kept).not.toContain("a password for the mail server");
  await page.getByLabel("Send it to").fill("robin@example.com");
  await page.getByRole("button", { name: "Send a test letter" }).click();
  await expect(beside(page)).toContainText("The letter was not sent.");
  // An invitation whose letter cannot go is listed, with why, and leads to the invitation.
  await ask(page, hallkeep, "POST", "/invitations", { address: "noor@example.com" });
  const failed = page.getByRole("list", { name: "Letters of invitations that did not go" });
  await expect(async () => {
    await page.reload();
    await expect(failed).toContainText("To noor@example.com", { timeout: 2_000 });
  }).toPass({ timeout: 30_000 });
  await expect(failed).toContainText("Written today at");
  await shown(page, "walk-mail");

  await list.getByRole("button", { name: /The audit log/ }).click();
  await page.getByLabel("Days that an entry is kept").fill("90");
  await expect(beside(page)).toContainText("Entries older than 90 days are removed");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("Tick the box first");
  await page.getByRole("checkbox", { name: /Remove what is older than 90 days/ }).check();
  await shown(page, "walk-log-kept");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Entries are kept 90 days");

  await list.getByRole("button", { name: /The name/ }).click();
  await page.getByLabel("What people call it").fill("Northwind Dental Care");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Northwind Dental Care · northwind-dental");
});

// The counts that tell the orders apart are hard to bring about in a browser, so they are made up.
test("what a change does to people is said with how many, the gravest first", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const counts = { ready: 6, second_step: 0, another_way: 0, no_way: 1 };
  const none = { second_step: 0, another_way: 0, no_way: 0 };
  const touches = (worse: Partial<typeof none>, joined_lately = 0, address_not_said = 0) => ({
    json: {
      people: 7,
      joined_lately,
      address_not_said,
      now: counts,
      // biome-ignore lint/suspicious/noThenProperty: the API's word, beside "now"
      then: counts,
      worse: { ...none, ...worse },
    },
  });
  const refusal = {
    status: 422,
    json: {
      code: "rules_shut_out_maker",
      title: "These rules would shut out whoever makes them",
      detail: "These rules ask for a password. You would shut yourself out. Nothing was changed.",
      fix: "Sign in with a password first, then save again.",
    },
  };
  let answer: () => Promise<object> = async () => refusal;
  const asked: { body: unknown; version: string | undefined }[] = [];
  await page.route("**/rules/touches", async (route) => {
    const request = route.request();
    asked.push({ body: request.postDataJSON(), version: request.headers()["if-match"] });
    await route.fulfill(await answer());
  });
  await page.goto(`${home}/settings?open=setting.signin`);
  const passkey = page.getByRole("checkbox", { name: /A passkey/ });
  const said = beside(page).getByRole("status").filter({ hasText: "What this does to people" });

  // What Save would refuse is said before it is pressed, and once after it was.
  await passkey.uncheck();
  await expect(said).toContainText("You would shut yourself out.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("You would shut yourself out.");
  await expect(said).toHaveCount(0);
  await expect(beside(page).getByText("You would shut yourself out.")).toHaveCount(1);
  await passkey.check();

  // The totals are as they were: it is said by who stands lower.
  answer = async () => touches({ second_step: 1, another_way: 1, no_way: 2 }, 2, 1);
  await passkey.uncheck();
  await expect(said.locator("p")).toHaveText([
    "2 people could not get in any more and would need a recovery.",
    "1 person has to set up something else first, such as a passkey.",
    "1 person has no second step and will be asked for one.",
    "2 people who joined in the last seven days are not counted here.",
    "1 person has not said yet that their address is theirs, so this cannot be told for them.",
    "It counts at once, also for those who are signed in: whoever does not meet it has to sign in again.",
  ]);
  expect(asked.at(-1)?.body).toEqual({ methods: ["password"] });
  expect(asked.at(-1)?.version).toBeTruthy();
  await held(page, "walk-touches", "wide");

  // While the next one is counted, nothing is said of the one before.
  let release = () => {};
  const counted = new Promise<void>((resolve) => {
    release = resolve;
  });
  answer = async () => {
    await counted;
    return touches({});
  };
  const before = asked.length;
  await page.getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect.poll(() => asked.length).toBe(before + 1);
  await expect(said.locator("p")).toHaveText(["Counting whom this touches…"]);
  release();
  await expect(said.locator("p")).toHaveText([
    "Nobody has to set anything up because of this.",
    "It counts at once, also for those who are signed in: whoever does not meet it has to sign in again.",
    "People can also sign in with a code by mail.",
  ]);

  // Back as it was, there is nothing to say.
  await page.getByRole("button", { name: "Put it back as it was" }).click();
  await expect(said).toHaveCount(0);

  // Where nobody counted, the worst is said of a second step, with a mail server and without one.
  answer = async () => ({ status: 404, json: { code: "not_found", title: "Not found" } });
  await page.route("**/api/v1/organizations/*/rules", async (route) => {
    const read = await route.fetch();
    const made = { second_step: false, set_by_file: "hallkeep.toml" };
    await route.fulfill({ response: read, json: { ...(await read.json()), ...made } });
  });
  await page.goto(`${home}/settings?open=setting.signin`);
  await expect(beside(page)).toContainText("The configuration file hallkeep.toml sets this.");
  await expect(page.getByRole("list", { name: "Settings" })).toContainText(
    "hallkeep.toml sets this",
  );
  await page.getByRole("checkbox", { name: "Ask for a second step" }).check();
  await expect(said).toContainText("no second step may not get in any more");
  await page.getByRole("button", { name: "Put it back as it was" }).click();
  await page.route("**/api/v1/organizations/*/mail", async (route) => {
    await route.fulfill({ json: { through: "nothing", notes: [] } });
  });
  await page.reload();
  await page.getByRole("checkbox", { name: "Ask for a second step" }).check();
  await expect(said).toContainText("There is no mail server");
  await expect(said).toContainText("could not be counted");
  await expect(said).not.toContainText("is asked to set one up");
});

for (const lost of [true, false]) {
  test(`passwords go, and the count is ${lost ? "lost" : "on its way"}`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    const { home } = await northwind(hallkeep, page);
    await page.goto(`${home}/settings?open=setting.signin`);
    const said = beside(page).getByRole("status").filter({ hasText: "What this does to people" });
    await page.getByRole("checkbox", { name: /A code by mail/ }).check();
    await expect(said).toContainText("People can also sign in with a code by mail.");
    let release = () => {};
    const later = new Promise<void>((resolve) => {
      release = resolve;
    });
    let asked = 0;
    await page.route("**/rules/touches", async (route) => {
      asked += 1;
      if (lost && asked === 1) return route.abort();
      if (!lost) await later;
      return route.continue();
    });
    await page.getByRole("checkbox", { name: /A password/ }).uncheck();
    await expect.poll(() => asked).toBe(1);
    await expect(said).toContainText(lost ? "could not be counted" : "Counting");
    await expect(said).not.toContainText("has to set up another way when they next sign in");
    // Nothing is said of the change before, such as that nobody has to set anything up.
    if (!lost) await expect(said.locator("p")).toHaveText(["Counting whom this touches…"]);
    if (lost) {
      await expect(said).toContainText("may not get in any more and would then need a recovery.");
      await held(page, "walk-uncounted", "wide", true);
      await page.getByRole("button", { name: "Count again" }).click();
      await expect(said).toBeFocused();
    }
    release();
    await expect(said).toContainText("who joined in the last seven days are not counted here.");
    await expect(said).not.toContainText("may not get in");
  });
}

test("an answer takes the cursor from nobody who types a password by then", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/settings?open=setting.mail`);
  const sender = page.getByLabel("Which address do letters come from?");
  const password = page.getByLabel("Password of that login");
  await page.getByLabel("Which mail server?").fill("localhost");
  await sender.fill("nobody");
  let answer = () => {};
  const held = new Promise<void>((done) => {
    answer = done;
  });
  await page.route("**/organizations/*/mail", async (route) => {
    if (route.request().method() === "PATCH") await held;
    await route.fallback();
  });
  await page.getByRole("button", { name: "Save" }).click();
  await password.focus();
  await page.keyboard.type("seven green");
  answer();
  await expect(sender).toHaveAttribute("aria-invalid", "true");
  await page.keyboard.type(" boats");
  await expect(password).toHaveValue("seven green boats");
  await expect(sender).toHaveValue("nobody");
  // Whoever waits for the answer is led to what is wrong.
  await page.getByRole("button", { name: "Save" }).click();
  await expect(sender).toBeFocused();
});

test("a test letter that goes is said to have been taken", async ({ page, context }) => {
  // A mail server of the organization's own on this machine, which the operator allows.
  const hallkeep = await Hallkeep.start({ HALLKEEP_OUTGOING_NETWORKS: "127.0.0.0/8,::1/128" });
  const own = await Mailbox.open("127.0.0.1", 2525);
  try {
    await Device.in(context, page);
    await setUp(hallkeep, page);
    await page.goto(`${hallkeep.address}/console/northwind-dental/settings?open=setting.mail`);
    await page.getByLabel("Which mail server?").fill("localhost");
    await page.getByLabel("Which address do letters come from?").fill("login@example.com");
    await page.getByText("Advanced").click();
    await page.getByLabel("Security on the way").selectOption("none");
    await page.getByLabel("Port").fill("2525");
    await page.getByRole("button", { name: "Save" }).click();
    await expect(beside(page)).toContainText("Through localhost");
    await page.getByLabel("Send it to").fill("robin@example.com");
    await page.getByRole("button", { name: "Send a test letter" }).click();
    await expect(beside(page)).toContainText(
      "The mail server took the letter to robin@example.com.",
    );
    await expect.poll(() => own.to("robin@example.com").length).toBe(1);
    await shown(page, "letter-went");
  } finally {
    own.close();
    await hallkeep.stop();
  }
});

pictures(async ({ look }) => {
  await look("settings", "/settings");
  await look("settings-signin", "/settings?open=setting.signin");
  await look("settings-mail", "/settings?open=setting.mail");
});

test("a code by mail is not offered as a way in where no letter can be sent", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  // As an installation without a mail server answers, and then an organization with one of its own.
  let through = "nothing";
  await page.route("**/api/v1/organizations/*/mail", async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), through } });
  });
  await page.goto(`${home}/settings?open=setting.signin`);
  await expect(beside(page)).toContainText("There is no mail server here, so no code is sent");
  await beside(page).getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect(beside(page)).toContainText("What this does to people");
  await expect(beside(page)).not.toContainText("People can also sign in with a code by mail.");
  await expect(beside(page)).toContainText("No code can be sent, so nobody gets in by one.");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark" });
  await held(page, "code-without-mail", "360-dark", true);
  // The page is told of no server but theirs, and a code goes through the installation's alone.
  through = "own";
  await page.reload();
  await expect(beside(page)).toContainText("A code goes through the server of whoever runs Hallkeep, not yours.");
  await beside(page).getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect(beside(page)).toContainText("What this does to people");
  await expect(beside(page)).toContainText(
    "Where whoever runs Hallkeep has a mail server, people can also sign in with a code by mail.",
  );
  await held(page, "code-own-mail", "360-dark", true);
  // The page may be asking once more as the test ends.
  await page.unrouteAll({ behavior: "ignoreErrors" });
});

test("the domains say what became of them, and their failing takes no other setting along", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings?open=setting.domains`);
  const domain = page.getByLabel("Domain", { exact: true });
  const add = page.getByRole("button", { name: "Add", exact: true });
  await domain.fill("münchen.example");
  await add.click();
  await expect(beside(page)).toContainText("Add it as xn--mnchen-3ya.example.");
  await domain.fill("xn--mnchen-3ya.example");
  await add.click();
  const check = page.getByRole("button", { name: "Check xn--mnchen-3ya.example now" });
  await check.click();
  await expect(beside(page)).toContainText(/Not proven\..* Last looked today at \d\d:\d\d\./);

  // Another admin removes it while this page is open.
  await ask(page, hallkeep, "DELETE", "/domains/xn--mnchen-3ya.example");
  await page.getByRole("button", { name: "Remove xn--mnchen-3ya.example" }).waitFor();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await domain.fill("lakeside.example");
  await add.click();
  await expect(beside(page)).toContainText(
    "xn--mnchen-3ya.example is not here any more: somebody else removed it.",
  );
  await held(page, "domain-gone", "1440");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark" });
  await held(page, "domain-gone", "360-dark", true);
  // One that is removed here is not told as somebody else's doing.
  await page.getByRole("button", { name: "Remove lakeside.example" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove lakeside.example" }).click();
  await expect(beside(page)).toContainText("No domain yet.");
  await expect(beside(page)).not.toContainText("lakeside.example is not here");

  await page.route("**/api/v1/organizations/*/domains", (route) => route.abort());
  await page.goto(`${home}/settings`);
  const list = page.getByRole("list", { name: "Settings" });
  await expect(list).toContainText("Could not be read just now");
  await expect(list).toContainText("How people sign in");
});

test("a domain is added, proven, lets people join and is removed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings`);
  const list = page.getByRole("list", { name: "Settings" });
  await expect(list).toContainText("None added");
  await list.getByRole("button", { name: /Your domains/ }).click();
  await page.getByLabel("Domain", { exact: true }).fill("Lakeside.Example");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(beside(page)).toContainText("_hallkeep.lakeside.example");
  const server = new URL(hallkeep.address).host;
  await expect(beside(page)).toContainText(`hallkeep-domain=${server}/`);
  await expect(beside(page)).toContainText(`set it only if ${server} is where you are signed in`);
  await expect(beside(page)).toContainText("Not looked at yet.");
  await expect(list).toContainText("1 added, none proven");
  // The name is one that nobody holds, so whatever answers, it is not proven.
  await page.getByRole("button", { name: "Check lakeside.example now" }).click();
  await expect(beside(page)).toContainText("Not proven.");
  await shown(page, "walk-domain-added");

  await hallkeep.database`UPDATE domains SET found = 'here', seen_at = now(), told_proven = true`;
  // Nobody joins by it unless the organization is a customer of an app.
  await page.reload();
  await expect(beside(page)).toContainText("You are a customer of none.");
  await ask(page, hallkeep, "POST", "/apps/wiki/sign-up", { owner: "robin@example.com" });
  // Said once, where an organization is made: here it is said afterwards.
  await hallkeep.database.begin(async (database) => {
    await database`SET LOCAL session_replication_role = replica`;
    await database`UPDATE organizations o SET customer_of_organization = a.organization_id,
      customer_of_app = a.id FROM apps a WHERE a.name = 'wiki' AND o.name = 'northwind-dental'`;
  });
  await page.reload();
  // A customer's admin has it under "Sign-in", beside the two other groups that are theirs.
  const theirs = page.getByRole("list", { name: "Sign-in" });
  await expect(theirs.getByRole("button")).toHaveCount(3);
  await expect(theirs.getByRole("button", { name: /Your domains/ })).toBeVisible();
  await expect(beside(page)).toContainText("Proven. The record was there");
  await expect(beside(page)).toContainText(
    "Turned on, whoever can receive a letter at any address of lakeside.example can join, also former staff",
  );
  await expect(beside(page)).toContainText("and get Wiki.");
  await page.getByRole("button", { name: "Let people at lakeside.example join" }).click();
  await expect(beside(page)).toContainText("Joining is on: whoever can receive a letter");
  // The button that stands there next takes no key pressed at once, nor the second click of a double click.
  const stop = page.getByRole("button", { name: "Stop letting people at lakeside.example join" });
  const join = page.getByRole("button", { name: "Let people at lakeside.example join" });
  await expect(stop).toBeVisible();
  await page.waitForTimeout(700);
  await stop.press("Enter");
  // Looked for at each frame: `expect` looks again after up to a whole second, and by then it takes a press.
  await page.waitForFunction(
    (says) => document.activeElement?.textContent?.trim() === says,
    "Let people at lakeside.example join",
  );
  await page.keyboard.press("Enter");
  await join.dblclick();
  await page.waitForTimeout(700);
  await expect(join).toBeVisible();
  await join.click();
  await expect(stop).toBeVisible();
  await shown(page, "walk-domain-joins");
  await page.getByRole("button", { name: "Stop letting people at lakeside.example join" }).click();
  await expect(
    page.getByRole("button", { name: "Let people at lakeside.example join" }),
  ).toBeVisible();

  await page.getByRole("button", { name: "Remove lakeside.example" }).click();
  const asked = page.getByRole("alertdialog");
  await expect(asked).toContainText("Whoever joined by it stays.");
  await asked.getByRole("button", { name: "Remove lakeside.example" }).click();
  await expect(beside(page)).toContainText("No domain yet.");
  await expect(theirs).toContainText("None added");
});

test("two admins at how long a sign-in lasts undo nothing of each other's", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const now = () =>
    ask<{ longest_hours: number; idle_minutes: number }>(page, hallkeep, "GET", "/rules");
  const theirs = (rules: object) => ask(page, hallkeep, "PATCH", "/rules", rules);
  await page.goto(`${home}/settings?open=setting.lasting`);
  const longest = page.getByRole("textbox", { name: "Sign in again after at most" });
  const unit = page.getByLabel("Unit of the longest time");
  const save = page.getByRole("button", { name: "Save" });
  await expect(longest).toHaveValue("7");
  await expect(unit).toHaveValue("days");

  // Theirs is 7 too, and of hours: a number and its unit are one thing, and 14 days would undo it unseen.
  await longest.fill("14");
  await theirs({ longest_hours: 7 });
  await save.click();
  await expect(beside(page)).toContainText("Someone changed this while you were at it");
  await expect(beside(page)).toContainText("7 hours");
  expect((await now()).longest_hours).toBe(7);
  await page.getByRole("button", { name: "Use theirs" }).click();
  await expect(longest).toHaveValue("7");
  await expect(unit).toHaveValue("hours");

  // Another setting of the two: both stay.
  await longest.fill("9");
  await theirs({ idle_minutes: 45 });
  await save.click();
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  expect(await now()).toMatchObject({ longest_hours: 9, idle_minutes: 45 });

  // Kept against theirs, it is what stands there, with its unit.
  await longest.fill("3");
  await unit.selectOption("days");
  await theirs({ longest_hours: 12 });
  await save.click();
  await page.getByRole("button", { name: "Keep mine" }).click();
  await save.click();
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  expect(await now()).toMatchObject({ longest_hours: 72, idle_minutes: 45 });
});

test("days of the log that are more here and fewer by now ask for the tick", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const kept = async () =>
    (await ask<{ audit_kept_days: number }>(page, hallkeep, "GET", "")).audit_kept_days;
  await page.goto(`${home}/settings?open=setting.log`);
  const days = page.getByRole("textbox", { name: "Days that an entry is kept" });
  const save = page.getByRole("button", { name: "Save" });
  await expect(days).toHaveValue("365");
  await days.fill("500");
  await expect(page.getByRole("checkbox")).toHaveCount(0);
  await ask(page, hallkeep, "PATCH", "", { audit_kept_days: 1000 });
  await save.click();
  await expect(beside(page)).toContainText("Someone changed this while you were at it");
  expect(await kept()).toBe(1000);
  await page.getByRole("button", { name: "Keep mine" }).click();
  await expect(page.getByRole("checkbox", { name: /older than 500 days/ })).not.toBeChecked();
  await save.click();
  await expect(beside(page)).toContainText("Tick the box first");
  expect(await kept()).toBe(1000);
});
