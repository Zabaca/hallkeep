import type { Page } from "@playwright/test";
import { beside, held, northwind, pictures, title } from "./console.ts";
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
  await expect(list.getByRole("button")).toHaveCount(5);
  await expect(list).toContainText("With a passkey or a password, and a second step");
  await shown(page, "walk-settings");

  // Nobody shuts themselves out: whoever signed in with a passkey cannot take passkeys away.
  await list.getByRole("button", { name: /How people sign in/ }).click();
  await page.getByRole("checkbox", { name: /A passkey/ }).uncheck();
  await expect(beside(page)).toContainText("Signing in with a passkey no longer counts.");
  await expect(beside(page)).toContainText("It counts at once");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("These rules ask for a password");
  await expect(beside(page)).toContainText("then save again");
  await expect(beside(page)).toContainText("You would shut yourself out. Nothing was changed.");
  await shown(page, "walk-refused");
  await page.getByRole("checkbox", { name: /A passkey/ }).check();
  await page.getByRole("checkbox", { name: /A code by mail/ }).check();
  await expect(beside(page)).toContainText("People can also sign in with a code by mail.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(title(page).first()).toHaveText("1 setting is not the usual");

  await list.getByRole("button", { name: /How long a sign-in lasts/ }).click();
  await page.getByLabel("Sign in again after at most").fill("1");
  await expect(beside(page)).toContainText("whoever signed in more than 24 hours ago");
  // The program does not count yet, and the page says so.
  await expect(beside(page)).toContainText("could not be counted");
  await shown(page, "walk-lasting");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("For 24 hours at most, or until 24 hours without use");
  await expect(title(page).first()).toHaveText("2 settings are not the usual");

  await list.getByRole("button", { name: /Mail/ }).click();
  await page.getByLabel("Which mail server?").fill("localhost");
  await page.getByLabel("Which address do letters come from?").fill("login@example.com");
  await page.getByLabel("What does it know Hallkeep by?").fill("hallkeep");
  await page.getByLabel("Password of that login").fill("a password for the mail server");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(list).toContainText("Through localhost");
  // A mail server of their own is nothing unusual.
  await expect(title(page).first()).toHaveText("2 settings are not the usual");
  // The password was sent once and is kept nowhere.
  await expect(page.getByLabel("Password of that login")).toHaveValue("");
  const kept = await page.evaluate(() => JSON.stringify([sessionStorage, localStorage]));
  expect(kept).not.toContain("a password for the mail server");
  await page.getByLabel("Send it to").fill("robin@example.com");
  await page.getByRole("button", { name: "Send a test letter" }).click();
  await expect(beside(page)).toContainText("The letter was not sent.");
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

// The route that counts is not in the program yet, so its answers are made up here.
test("what a change does to people is said with how many, the gravest first", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const counts = { ready: 6, second_step: 0, another_way: 0, no_way: 1 };
  const signedIn = { people: 4, again: 0, too_long: 0, away_too_long: 0, proved_too_little: 0 };
  const touches = (then: Partial<typeof counts>, again = 0) => ({
    json: {
      people: 7,
      now: counts,
      // biome-ignore lint/suspicious/noThenProperty: the API's word, beside "now"
      then: { ...counts, ...then },
      signed_in: { ...signedIn, again },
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

  answer = async () => touches({ ready: 2, second_step: 1, another_way: 1, no_way: 3 }, 3);
  await passkey.uncheck();
  await expect(said.locator("p")).toHaveText([
    "2 people could not get in any more and would need a recovery.",
    "1 person has to set up something else first, such as a passkey.",
    "1 person has no second step and will be asked for one.",
    "3 people who are signed in now have to sign in again, at once.",
  ]);
  expect(asked.at(-1)?.body).toEqual({ methods: ["password"] });
  expect(asked.at(-1)?.version).toBeTruthy();
  await held(page, "walk-touches", "wide");

  // While the next one is counted, the last words stay.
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
  await expect(said).toContainText("2 people could not get in any more");
  release();
  await expect(said.locator("p")).toHaveText([
    "Nobody has to sign in again or set anything up because of this.",
    "People can also sign in with a code by mail.",
  ]);

  // Back as it was, there is nothing to say.
  await page.getByRole("button", { name: "Put it back as it was" }).click();
  await expect(said).toHaveCount(0);

  // Where nobody counted and there is no mail server, nobody is said to be asked for a second step.
  await page.route("**/api/v1/organizations/*/mail", async (route) => {
    await route.fulfill({ json: { through: "nothing", notes: [] } });
  });
  answer = async () => ({ status: 404, json: { code: "not_found", title: "Not found" } });
  await page.route("**/api/v1/organizations/*/rules", async (route) => {
    const read = await route.fetch();
    await route.fulfill({ response: read, json: { ...(await read.json()), second_step: false } });
  });
  await page.goto(`${home}/settings?open=setting.signin`);
  await page.getByRole("checkbox", { name: "Ask for a second step" }).check();
  await expect(said).toContainText("There is no mail server");
  await expect(said).toContainText("could not be counted");
  await expect(said).not.toContainText("is asked to set one up");
  await page.getByRole("button", { name: "Put it back as it was" }).click();

  answer = async () => touches({}, 1);
  await page.goto(`${home}/settings?open=setting.lasting`);
  await page.getByLabel("Sign in again after at most").fill("1");
  await expect(said).toContainText("1 person who is signed in now has to sign in again, at once.");
  expect(asked.at(-1)?.body).toEqual({ longest_hours: 24 });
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
    await expect(beside(page)).toContainText("The mail server took the letter to robin@example.com.");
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
