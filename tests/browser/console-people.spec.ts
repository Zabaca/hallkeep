import { writeFile } from "node:fs/promises";
import type { Browser, Page } from "@playwright/test";
import { App } from "./app.ts";
import { addPeople, ask, beside, held, northwind, pictures, takesPress, title } from "./console.ts";
import { changed, leftApp } from "./console-people-departure.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

/** Another person at a device of their own. */
async function somebody(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  return page;
}

/** Somebody who was invited opens their letter and joins. */
async function joins(browser: Browser, hallkeep: Hallkeep, address: string, name: string) {
  const page = await somebody(browser);
  await page.goto(await hallkeep.mailbox.invitation(address));
  await page.getByLabel("Your name").fill(name);
  await page.getByLabel("Your name").press("Enter");
  // Whoever looks after something lands in the console, everyone else at their apps.
  await expect(page).toHaveURL(/\/(apps|console\/northwind-dental)$/);
  return page;
}

/** An app that everybody at the practice may open, and that renews on its own. */
async function timeClock(hallkeep: Hallkeep): Promise<App> {
  hallkeep.manage();
  const app = await App.add(hallkeep, "time-clock");
  hallkeep.run("app", "change", "time-clock", "--title", "Time clock", "--offline-access", "true");
  hallkeep.run("access", "grant", "--app", "time-clock", "--group", "everyone");
  app.scope = "openid profile email offline_access";
  return app;
}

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

for (const width of [1440, 360]) {
  test(`at ${width} px someone is added, joins, opens an app, and loses it when they leave`, async ({
    hallkeep,
    device: _,
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    const phone = width === 360;
    const { home } = await northwind(hallkeep, page);
    const app = await timeClock(hallkeep);
    const height = phone ? 780 : 900;
    await page.setViewportSize({ width, height });

    await page.goto(`${home}/people`);
    await expect(title(page)).toHaveText("7 people");
    await page.getByRole("button", { name: "Add someone" }).click();
    await page.getByLabel("Email address").fill("lena@example.com\nNoor Haddad <noor@example.com>");
    await page.getByRole("checkbox", { name: "Everyone at the practice" }).check();
    if (!phone) await shown(page, "walk-add");
    await page.getByRole("button", { name: "Send 2 invitations" }).click();
    await expect(page.getByRole("heading", { name: "Both are invited" })).toBeVisible();
    if (!phone) await shown(page, "walk-added");

    const lena = await joins(browser, hallkeep, "lena@example.com", "Lena Ortiz");
    await lena.goto(app.address);
    await expect(lena.locator("body")).toContainText("Hello Lena Ortiz");
    expect(await app.refresh()).toBe(200);

    await page.goto(`${home}/people`);
    await expect(title(page)).toHaveText("8 people");
    await expect(page.getByText("1 invitation is still open.")).toBeVisible();
    if (!phone) await shown(page, "walk-list");
    await page.getByRole("button", { name: /Noor Haddad/ }).click();
    await expect(beside(page)).toContainText("A letter with the link went to noor@example.com");
    await expect(beside(page)).toContainText("The group Everyone at the practice.");
    if (!phone) await shown(page, "walk-invitation");

    await page.goto(`${home}/people`);
    await page.getByLabel("Find by name or address").fill("lena");
    await page.getByRole("button", { name: /Lena Ortiz/ }).click();
    await expect(beside(page)).toContainText("Can open 3 apps");
    await expect(beside(page)).toContainText("The last app they opened was Time clock");
    if (!phone) await shown(page, "walk-person");

    await page.getByRole("button", { name: "Lena Ortiz is leaving" }).click();
    await expect(beside(page)).toContainText("Ends at once: their membership, 3 apps, 1 group");
    const yes = page.getByRole("button", { name: "Yes, end Lena Ortiz's membership" });
    // On a wide screen the question is on the first screen, and on a phone at most one away.
    await expect(yes).toBeVisible();
    const box = await yes.boundingBox();
    expect((box?.y ?? Number.MAX_VALUE) + (box?.height ?? 0)).toBeLessThan(
      phone ? 2 * height : height,
    );
    if (!phone) await shown(page, "walk-leaving");
    await page.getByText("Ends at once:").click();
    await expect(beside(page)).toContainText(
      "Their access to 3 apps: Nextcloud, Time clock and Wiki.",
    );
    await expect(beside(page)).toContainText("Their place in Everyone at the practice.");
    await yes.click();

    const report = beside(page);
    await expect(report.getByRole("heading", { level: 1 })).toHaveText("Lena Ortiz is out");
    await expect(report).toContainText(
      "They can no longer sign in with Hallkeep to anything as a member of Northwind Dental.",
    );
    await expect(report).toContainText(
      "Their sign-in to Hallkeep itself stays theirs.",
    );
    await expect(report).toContainText(/Ended today at \d\d:\d\d by you\./);
    // What they used stands open, what they never used is folded, and no app is named twice.
    await expect(report.getByRole("button", { name: /Time clock/ })).toHaveCount(1);
    await expect(report).toContainText("They last signed in today at");
    await expect(report.locator(".waiting")).toContainText("An app with a password of its own");
    await expect(report.getByText("2 more that they could open.")).toBeVisible();
    await expect(report.getByRole("button", { name: /Nextcloud/ })).toBeHidden();
    await expect(report).toContainText("may still accept them");
    await expect(report).toContainText("This report can be opened until");
    // They stay in the list beside, though they are gone from the organization.
    if (!phone) {
      await expect(page.getByRole("button", { name: /Lena Ortiz/ })).toContainText("Left today");
    }
    expect(await app.refresh()).toBe(400);
    if (!phone) await shown(page, "walk-left");

    // After the five minutes, nothing is said of them.
    await page.clock.install({ time: Date.now() + 6 * 60_000 });
    await page.reload();
    await expect(report).toContainText("Lena Ortiz is out");
    await expect(report).not.toContainText("may still accept them");
    app.stop();
  });
}

test("the invitation says under each group which apps it opens", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  // One that is off opens nothing.
  await ask(page, hallkeep, "PATCH", `/apps/${apps.get("nextcloud")}`, { enabled: false });
  await page.goto(`${home}/people?open=new-person`);
  for (const [group, opens] of [
    ["Everyone at the practice", "Opens Wiki"],
    ["Front desk", "Opens Patient recall"],
    ["Bookkeeping", "Opens no app"],
  ] as const) {
    const box = page.getByRole("checkbox", { name: group, exact: true });
    await expect(box).toHaveAccessibleDescription(opens);
  }
});

test("a link to pass on is shown once, and a new one ends the one before", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  await page.getByLabel("Email address").fill("lena@example.com");
  await page.getByText("Advanced").click();
  await page.getByRole("checkbox", { name: "I will pass the link on myself" }).check();
  await page.getByRole("button", { name: "Make the link" }).click();
  await expect(page.getByRole("heading", { name: "lena@example.com is invited" })).toBeVisible();
  const first = await page.locator(".secret-value code").innerText();
  expect(first).toContain("/invitation/");
  // Going on without saving it asks.
  await page.getByRole("button", { name: "Add more people" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("You have not saved");
  await page.getByRole("button", { name: "Back to the invitation link" }).click();
  await shown(page, "link");
  await page.getByRole("button", { name: "I have saved it" }).click();
  await expect(page.getByText("You saved the link.")).toBeVisible();
  await page.getByRole("button", { name: "Done" }).click();

  await page.getByRole("button", { name: /lena@example.com/ }).click();
  await expect(beside(page)).toContainText("No letter was sent.");
  await page.getByRole("button", { name: "Make a new link to hand on" }).click();
  const second = await page.locator(".secret-value code").innerText();
  expect(second).not.toBe(first);
  await page.getByRole("button", { name: "I have saved it" }).click();

  const lena = await somebody(browser);
  await lena.goto(first);
  await expect(lena.getByRole("heading", { level: 1 })).toHaveText(
    "This invitation does not work any more",
  );
  await lena.goto(second);
  await expect(lena.getByRole("heading", { level: 1 })).toHaveText("Join Northwind Dental");

  await page.getByRole("button", { name: "Open the new invitation" }).click();
  await page.getByRole("button", { name: "End the invitation" }).click();
  await page.getByRole("button", { name: "Yes, end it" }).click();
  await expect(page.getByRole("button", { name: /lena@example.com/ })).toHaveCount(0);
});

test("without a mail server the form says so, and an invitation that ran out can be sent anew", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.route("**/api/v1/organizations/*/mail", async (route) => {
    const answer = await route.fetch();
    const body = await answer.json();
    await route.fulfill({ response: answer, json: { ...body, through: "nothing" } });
  });
  await page.goto(`${home}/people?open=new-person`);
  await expect(beside(page)).toContainText("No mail server is set up");
  await expect(beside(page)).toContainText("hallkeep mail change");
  await expect(page.getByRole("button", { name: "Make the link" })).toBeVisible();
  await page.unroute("**/api/v1/organizations/*/mail");

  await ask(page, hallkeep, "POST", "/invitations", { address: "lena@example.com" });
  await hallkeep.database`UPDATE invitations
    SET created_at = now() - interval '10 days', expires_at = now() - interval '3 days'`;
  await page.goto(`${home}/people`);
  await page.getByRole("button", { name: /lena@example.com.*Link ran out/ }).click();
  await expect(beside(page)).toContainText("The link ran out");
  await shown(page, "expired");
  await page.getByRole("button", { name: "Send a new invitation" }).click();
  await expect(beside(page)).toContainText("A new letter is on its way to lena@example.com.");
});

test("addresses that are taken are said one by one, with the way to them", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  await page.getByRole("button", { name: "Send the invitation" }).click();
  await expect(page.getByText("Type an email address")).toBeVisible();
  // A wrong one is said to be wrong, at the field.
  await page.getByLabel("Email address").fill("nonsense");
  await page.getByRole("button", { name: "Send the invitation" }).click();
  await expect(page.getByText("nonsense is not an email address")).toBeVisible();
  // One alone keeps what was typed, with the problem at its field.
  await page.getByLabel("Email address").fill("ana.duarte@example.com");
  await page.getByRole("button", { name: "Send the invitation" }).click();
  await expect(page.locator("textarea[aria-invalid=true]")).toHaveValue("ana.duarte@example.com");

  await page.getByLabel("Email address").fill("ana.duarte@example.com, lena@example.com, nonsense");
  await page.getByRole("button", { name: "Send 3 invitations" }).click();
  // The button that was pressed is gone, and the focus is on what came of it.
  await expect(page.getByRole("heading", { name: "1 of 3 invited" })).toBeFocused();
  await expect(page.getByRole("list", { name: "Not invited" })).toContainText(
    "nonsense is not an email address",
  );
  await shown(page, "partly");
  await page.getByRole("button", { name: "Try those again" }).click();
  await expect(page.getByLabel("Email address")).toHaveValue("ana.duarte@example.com\nnonsense");
  await expect(page.getByLabel("Email address")).toBeFocused();
  await page.getByRole("button", { name: "Send 2 invitations" }).click();
  await page.getByRole("button", { name: "Open their page" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Ana Duarte");
});

test("the last owner cannot leave, and is told what to do; nobody recovers themselves", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people`);
  // The one in the list, and not the menu at the top.
  const list = page.getByRole("list", { name: "People" });
  await list.getByRole("button", { name: /Robin Vega/ }).click();
  await expect(beside(page)).toContainText("This is you");
  await expect(beside(page)).toContainText("Nobody starts a recovery for themselves.");
  await expect(beside(page).getByRole("link", { name: "How you sign in" })).toHaveAttribute(
    "href",
    "/ways-in",
  );
  await expect(beside(page)).toContainText("What you have set up to sign in with is yours.");
  // Hallkeep refuses the preview as it would refuse the ending, so nothing is asked.
  await page.getByRole("button", { name: "Leave Northwind Dental" }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(
    "What ends when you leave",
  );
  await expect(beside(page)).toContainText("Make somebody else an owner first");
  await expect(page.getByRole("button", { name: "Yes, end my membership" })).toHaveCount(0);
  await shown(page, "last-owner");
});

test("somebody is to leave on a date, which their page, the list and Home say until it is taken back", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await ask(page, hallkeep, "POST", `/people/${ana}/roles`, { role: "admin" });
  await page.goto(`${home}/people?open=leaving.${ana}`);
  await page.getByRole("radio", { name: "On a date" }).check();
  await expect(beside(page)).toContainText("Ana Duarte is an admin here and can see this date.");
  await expect(beside(page).getByLabel("Time")).toHaveValue("18:00");
  const set = page.getByRole("button", { name: "Set the date" });
  const day = beside(page).getByLabel("Date", { exact: true });
  // Without a day the field says what is wrong.
  await set.click();
  await expect(day).toHaveAttribute("aria-invalid", "true");
  const inFiveDays = new Date(Date.now() + 5 * 86_400_000).toISOString().slice(0, 10);
  await day.fill(inFiveDays);
  await shown(page, "leaving-on-a-date");
  await set.click();
  await expect(beside(page)).toContainText(/Leaves on .+ at 18:00\./);
  await expect(beside(page)).toContainText("Set by you.");
  await shown(page, "leaves-on");
  await page.goto(`${home}/people`);
  await expect(page.getByRole("list", { name: "People" })).toContainText(/Leaves \d/);
  await page.goto(home);
  const leaving = page.getByRole("region", { name: "Leaving" });
  await expect(leaving).toContainText(/Ana Duarte leaves on .+ at 18:00\./);
  await shown(page, "home-leaving");
  await leaving.getByRole("button", { name: /Ana Duarte/ }).click();
  await page.getByRole("button", { name: "Take the date back" }).click();
  await expect(beside(page).getByRole("button", { name: "Take the date back" })).toHaveCount(0);
  await expect(beside(page)).not.toContainText("Leaves on");
});

test("a helper starts a recovery and changes nothing else; it is told while it is under way", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  hallkeep.manage();
  hallkeep.run("person", "invite", "kim@example.com", "--role", "helper");
  hallkeep.run("person", "invite", "lena@example.com");
  const kim = await joins(browser, hallkeep, "kim@example.com", "Kim Lund");
  await joins(browser, hallkeep, "lena@example.com", "Lena Ortiz");

  await kim.goto(`${home}/people`);
  await expect(kim.getByRole("button", { name: "Add someone" })).toHaveCount(0);
  await kim.getByRole("button", { name: /Lena Ortiz/ }).click();
  await expect(beside(kim)).toContainText("They can open no app yet");
  await expect(kim.getByRole("button", { name: /is leaving/ })).toHaveCount(0);
  await expect(beside(kim).getByRole("button", { name: "Take out" })).toHaveCount(0);
  await kim.getByText("They cannot sign in").click();
  await kim.getByRole("button", { name: "Send Lena Ortiz a recovery link" }).click();
  await expect(beside(kim)).toContainText("A letter with the link goes to their own address");
  await expect(beside(kim)).toContainText("A recovery was started today at");
  await expect(beside(kim)).toContainText(
    /by you\. The link works until (today at|\d{1,2} [A-Z][a-z]+ at) /,
  );
  await expect(beside(kim)).toContainText("If no letter comes, stop this one and send another.");
  await shown(kim, "recovery");
  const link = await hallkeep.mailbox.link("lena@example.com");

  // It is under way for whoever looks, also after loading the page again, and it can be stopped.
  await kim.reload();
  await expect(beside(kim)).toContainText("A recovery was started today at");
  await beside(kim).getByRole("button", { name: "Stop it" }).click();
  await expect(beside(kim).getByText("Stopped. No letter or link of it works")).toBeFocused();
  await expect(beside(kim)).not.toContainText("A recovery was started");
  await expect(beside(kim).getByRole("button", { name: "Stop it" })).toHaveCount(0);
  const outsider = await browser.newPage();
  await outsider.goto(link);
  await expect(outsider.locator("body")).toContainText("This link does not work any more");
  await outsider.close();

  // An owner is out of a helper's reach.
  await kim.goto(`${home}/people?open=person.${people.get("Ana Duarte")}`);
  await expect(beside(kim)).toContainText("They cannot sign in");
  const [owner] = await hallkeep.database`
    SELECT id FROM memberships WHERE address = 'robin@example.com'`;
  await kim.goto(`${home}/people?open=person.${owner?.id}`);
  await expect(beside(kim)).toContainText("What they can open");
  await expect(beside(kim)).not.toContainText("They cannot sign in");
  // The line does not offer what a helper may not do.
  const line = kim.getByRole("combobox", { name: "Find something, or say what you want done" });
  await line.fill("jonas is leaving");
  await expect(kim.getByRole("option", { name: /Jonas Weber/ })).toBeVisible();
  await expect(kim.getByRole("option", { name: /is leaving/ })).toHaveCount(0);
  await line.fill("");
  await kim.goto(`${home}/people?open=new-person`);
  await expect(kim.getByRole("heading", { name: /not yours|cannot|allowed/i })).toBeVisible();
});

test("roles are given and taken, and taking asks first", async ({ hallkeep, device: _, page }) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=person.${people.get("Ana Duarte")}`);
  await page.getByText("Advanced").click();
  await page.getByLabel("Give a role").selectOption("admin");
  await expect(beside(page)).toContainText("An admin changes the settings");
  await page.getByRole("button", { name: "Give the admin role" }).click();
  await expect(page.getByRole("button", { name: "Take the admin role" })).toBeVisible();
  await expect(beside(page)).toContainText("1 not the usual");
  await shown(page, "roles");
  await page.getByRole("button", { name: "Take the admin role" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("They can no longer change settings");
  await page.getByRole("button", { name: "Yes, take the admin role" }).click();
  await expect(beside(page)).toContainText("all as usual");
});

test("a name that somebody else changed meanwhile is not written over", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte");
  await page.goto(`${home}/people?open=person.${ana}`);
  await page.getByText("Advanced").click();
  await page.getByLabel("What they are called").fill("Ana D.");
  await hallkeep.database`UPDATE memberships SET name = 'Ana Maria Duarte', version = version + 1
    WHERE id = ${ana as string}`;
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Someone changed this while you were at it")).toBeVisible();
  await expect(beside(page)).toContainText("Ana Maria Duarte");
});

test("a changed address says that they confirm it themselves", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=person.${people.get("Ana Duarte")}`);
  await page.getByText("Advanced").click();
  await page.getByLabel("Address", { exact: true }).fill("ana@example.com");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(beside(page)).toContainText("Apps are told ana@example.com once they have said");
  await expect(beside(page)).toContainText("They are asked when they next open an app that uses it");
});

test("someone who left meanwhile is said to have, and the line finds who is leaving", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/people`);
  const line = page.getByRole("combobox", { name: "Find something, or say what you want done" });
  await line.fill("jonas is leaving");
  await page.getByRole("option", { name: /Jonas Weber is leaving/ }).click();
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText(
    "What ends when Jonas Weber leaves",
  );
  await ask(page, hallkeep, "DELETE", `/people/${people.get("Jonas Weber")}`);
  await page.getByRole("button", { name: "Yes, end Jonas Weber's membership" }).click();
  // The report, which says by whom and when.
  await expect(beside(page).getByRole("heading", { level: 1 })).toHaveText("Jonas Weber is out");
  await page.goto(`${home}/people?open=leaving.${people.get("Jonas Weber")}`);
  await expect(beside(page)).toContainText("They left already");
});

test("5,000 people are looked through by the server, and two of one name told apart", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const many = Array.from({ length: 5000 }, (_none, at) => ({
    name: `Member Number${at}`,
    address: `n${at}@example.com`,
  }));
  await addPeople(hallkeep, many);
  await addPeople(hallkeep, [
    { name: "Ana Duarte", address: "ana.d@example.com" },
    { name: "Łukasz Nørgaard", address: "ln@example.com" },
  ]);
  await ask(page, hallkeep, "POST", "/invitations", {
    address: "eo@example.com",
    name: "Éva Łąka",
  });
  await page.goto(`${home}/people`);
  // All of them are counted, though 50 are read.
  await expect(title(page)).toHaveText("5,009 people");
  const people = page.getByRole("list", { name: "People" });
  await expect(people.getByRole("listitem")).toHaveCount(50);
  await page.getByRole("button", { name: "Show what came before" }).click();
  await expect(people.getByRole("listitem")).toHaveCount(100);
  const began = Date.now();
  await page.getByLabel("Find by name or address").fill("number4777");
  await expect(people.getByRole("listitem")).toHaveText([/Member Number4777/]);
  await expect(title(page)).toHaveText("1 person found");
  console.log(`found among 5,000 people after ${Date.now() - began} ms`);
  await page.getByLabel("Find by name or address").fill("duarte");
  await expect(people.getByRole("listitem")).toHaveText([
    /Ana Duarte, ana\.d@example\.com|Ana Duarte, ana\.duarte@example\.com/,
    /Ana Duarte, ana/,
  ]);
  await expect(title(page)).toHaveText("2 people found");
  // Without marks, as people type: the members by the server, the invited by the page.
  await page.getByLabel("Find by name or address").fill("lukasz norgaard");
  await expect(people.getByRole("listitem")).toHaveText([/Łukasz Nørgaard/]);
  await page.getByLabel("Find by name or address").fill("eva laka");
  await expect(page.getByRole("region", { name: "Invited, not joined yet" })).toContainText(
    "Éva Łąka",
  );
  await page.getByLabel("Find by name or address").fill("nobody at all");
  await expect(page.getByText("Nobody is called that")).toBeVisible();
});

pictures(async ({ look, page, hallkeep, people }) => {
  const ana = people.get("Ana Duarte") as string;
  await changed(page, ana, () => ({
    apps: [
      leftApp("Wiki", {
        last_opened_at: new Date().toISOString(),
        sign_ins: { state: "told", at: new Date().toISOString(), why: null },
      }),
      leftApp("Nextcloud"),
    ],
    keys: [
      {
        id: crypto.randomUUID(),
        is_yours: false,
        agent: { id: crypto.randomUUID(), name: "deployer" },
        line: null,
        ticked: null,
      },
    ],
    files: [
      { file: "hallkeep.toml", in_effect: true, planned_at: null, line: null, ticked: null },
    ],
  }));
  await look("person", `?open=person.${ana}`);
  await look("people", "/people");
  await look("new-person", "/people?open=new-person");
  await look("leaving", `/people?open=leaving.${ana}`);
  await ask(page, hallkeep, "DELETE", `/people/${ana}`);
  await look("left", `/people?open=person.${ana}`);
});

test("an admin is not offered to end an owner, by the line or by the address", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { home } = await northwind(hallkeep, page);
  hallkeep.manage();
  await hallkeep.agentsWaitForNobody();
  hallkeep.run("person", "invite", "kim@example.com", "--role", "admin");
  const kim = await joins(browser, hallkeep, "kim@example.com", "Kim Lund");
  const [owner] = await hallkeep.database`
    SELECT id FROM memberships WHERE address = 'robin@example.com'`;
  await kim.goto(`${home}/people`);
  const line = kim.getByRole("combobox", { name: "Find something, or say what you want done" });
  await line.fill("robin is leaving");
  await expect(kim.getByRole("option", { name: /Robin Vega/ })).toBeVisible();
  await expect(kim.getByRole("option", { name: /is leaving/ })).toHaveCount(0);
  await kim.goto(`${home}/people?open=leaving.${owner?.id}`);
  await expect(beside(kim)).toContainText("Only someone with their role or a higher one");
  await expect(kim.getByRole("button", { name: /^Yes, end/ })).toHaveCount(0);
});

test("those that are tried again keep their names, groups and role", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  await page
    .getByLabel("Email address")
    .fill("Lena Ortiz <lena@example.com>\nHolm, Sara <sara@example.com>\nOle Berg\tole@example.com");
  await page.getByRole("checkbox", { name: "Front desk" }).check();
  await page.getByText("Advanced").click();
  await page.getByLabel("Role in Hallkeep").selectOption("helper");
  // The server is away after the first.
  let asked = 0;
  await page.route("**/invitations", async (route) => {
    if (route.request().method() !== "POST" || ++asked < 2) return route.continue();
    return route.abort("connectionrefused");
  });
  await page.getByRole("button", { name: "Send 3 invitations" }).click();
  await expect(page.getByRole("heading", { name: "1 of 3 invited" })).toBeVisible();
  await page.unroute("**/invitations");
  await page.getByRole("button", { name: "Try those again" }).click();
  await expect(page.getByRole("checkbox", { name: "Front desk" })).toBeChecked();
  await page.getByRole("button", { name: "Send 2 invitations" }).click();
  await expect(page.getByRole("heading", { name: "Both are invited" })).toBeVisible();
  const { items } = await ask<{
    items: { address: string; name: string; role: string; groups: { name: string }[] }[];
  }>(page, hallkeep, "GET", "/invitations?limit=200");
  const invited = items.map((one) => [one.address, one.name, one.role, one.groups[0]?.name]);
  expect(invited.toSorted()).toEqual([
    ["lena@example.com", "Lena Ortiz", "helper", "front-desk"],
    ["ole@example.com", "Ole Berg", "helper", "front-desk"],
    ["sara@example.com", "Holm, Sara", "helper", "front-desk"],
  ]);
});

test("a long list is sent whole, and what came of it fits on a few screens", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  const many = Array.from({ length: 130 }, (_none, at) =>
    at % 13 === 0 ? `wrong${at}` : `n${at}@example.com`,
  );
  await page.getByLabel("Email address").fill(many.join(", "));
  await page.getByRole("button", { name: "Send 130 invitations" }).click();
  await expect(page.getByRole("heading", { name: "120 of 130 invited" })).toBeFocused({
    timeout: 60_000,
  });
  await expect(page.getByText("120 letters with links are on their way.")).toBeVisible();
  await expect(page.getByRole("list", { name: "Not invited" }).getByRole("listitem")).toHaveCount(
    10,
  );
  expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBeLessThan(2500);
  await shown(page, "long-list");
  await page.getByText("See to whom, or make a link instead").click();
  await page.getByRole("button", { name: "Link instead for n1@example.com" }).click();
  await expect(page.locator(".secret-value code")).toContainText("/invitation/");
});

test("the focus follows what a press brought", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=new-person`);
  await page.getByLabel("Email address").fill("lena@example.com");
  await page.getByRole("button", { name: "Send the invitation" }).press("Enter");
  await expect(page.getByRole("heading", { name: "lena@example.com is invited" })).toBeFocused();
  // What a link made here does is said beside the button that makes it.
  await expect(
    page.locator(".action", { hasText: "Make a link to hand on instead" }),
  ).toContainText("takes the place of the one in the letter");
  const instead = page.getByRole("button", { name: "Make a link to hand on instead" });
  await takesPress(instead);
  await instead.press("Enter");
  await expect(page.locator("div[tabindex]").filter({ has: page.locator(".secret") })).toBeFocused();
  const saved = page.getByRole("button", { name: "I have saved it" });
  await expect(saved).toBeEnabled();
  await saved.press("Enter");
  await expect(page.getByText("You saved the link.")).toBeFocused();
});

test("several leave at once, or none does", async ({ hallkeep, device: _, page }) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/people`);
  await page.getByRole("button", { name: "Several are leaving" }).click();
  const leaf = beside(page);
  await expect(leaf.getByRole("heading", { level: 1 })).toHaveText("Several are leaving");
  // Whoever does it is not among those to tick.
  await expect(leaf.getByRole("checkbox", { name: /Robin Vega/ })).toHaveCount(0);
  await leaf.getByRole("checkbox", { name: /Ana Duarte/ }).check();
  const paste = leaf.getByLabel("Or paste addresses");
  await paste.fill("jonas.weber@example.com, nobody@example.com");
  await leaf.getByRole("button", { name: "See what ends" }).click();
  await expect(leaf).toContainText("Nobody who is here has: nobody@example.com.");
  await shown(page, "several-who");

  // One's own address is named, and nothing is done with anyone.
  await paste.fill("jonas.weber@example.com\nrobin@example.com");
  await leaf.getByRole("button", { name: "See what ends" }).click();
  await expect(leaf.getByRole("heading", { level: 1 })).toHaveText("1 cannot be ended");
  await expect(leaf).toContainText("You leave by yourself, not in a list of others. Do that on your own page.");
  await shown(page, "several-refused");
  await leaf.getByRole("button", { name: "Leave them out" }).click();

  await expect(leaf.getByRole("heading", { level: 1 })).toHaveText("What ends when these 2 leave");
  await expect(leaf).toContainText("Ends at once: their membership, 3 apps, 2 groups");
  await shown(page, "several-asked");
  await leaf.getByRole("button", { name: "Yes, end 2 memberships" }).click();
  await expect(leaf.getByRole("heading", { level: 1 })).toHaveText("2 people are out");
  await expect(leaf.getByRole("heading", { level: 1 })).toBeFocused();
  await shown(page, "several-out");
  const list = page.getByRole("list", { name: "People", exact: true });
  await expect(list).not.toContainText("Ana Duarte");
  await leaf.getByRole("button", { name: "Open Ana Duarte's report" }).click();
  await expect(leaf.getByRole("heading", { level: 1 })).toHaveText("Ana Duarte is out");
  await expect(leaf).toContainText("Left to do by hand");

  // On one date, for those who are still here.
  await page.goto(`${home}/people?open=several-leaving`);
  await leaf.getByRole("checkbox", { name: /Mina Okafor/ }).check();
  await leaf.getByRole("checkbox", { name: /Tomas Lind/ }).check();
  await expect(leaf).toContainText("2 people ticked: Mina Okafor and Tomas Lind.");
  await leaf.getByRole("button", { name: "See what ends" }).click();
  await leaf.getByRole("radio", { name: "On a date" }).check();
  await leaf.getByLabel("Date", { exact: true }).fill("2027-06-30");
  await leaf.getByRole("button", { name: "Set the date for 2 people" }).click();
  await expect(leaf.getByRole("heading", { level: 1 })).toContainText("2 people leave on 30 June");
  await leaf.getByRole("button", { name: "Open Mina Okafor" }).click();
  await expect(leaf).toContainText("30 June");
});

test("an agent's request to end several says how many, and names each", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  const plain = Array.from({ length: 12 }, (_none, at) => `Plain ${at}`);
  await addPeople(
    hallkeep,
    ["Kim Lind", ...plain].map((name) => ({
      name,
      address: `${name.toLowerCase().replace(" ", ".")}@example.com`,
    })),
  );
  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    INSERT INTO hallkeep.membership_roles (organization_id, membership_id, role_id)
      SELECT m.organization_id, m.id, r.id FROM hallkeep.memberships m
      JOIN hallkeep.roles r USING (organization_id)
      WHERE m.address = 'kim.lind@example.com' AND r.key = 'admin' AND r.app_id IS NULL;
    SET session_replication_role = origin`);
  hallkeep.manage();
  const addresses = ["kim.lind@example.com", ...plain.map((_, at) => `plain.${at}@example.com`)];
  await page.goto(hallkeep.asks("person", "end", ...addresses, "--yes"));
  await expect(page.getByRole("button", { name: /^Yes, end the membership of/ })).toHaveText(
    /Kim Lind.*, and 12 more things$/,
  );
  for (const name of plain) {
    await expect(page.getByText(`End the membership of "${name}"`)).toBeVisible();
  }
});

test("the report says all that Hallkeep does, also what it could not read or do", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people, apps } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  const now = new Date().toISOString();
  const signed = { last_opened_at: now };
  const unused = Array.from({ length: 230 }, (_none, at) => leftApp(`App ${at}`));
  const told = (state: string, why: string | null = null) => ({ state, at: now, why });
  const report = (_of: unknown, read: number) => ({
    apps: [
      leftApp("Wiki", {
        ...signed,
        id: apps.get("wiki") as string,
        launch_address: "https://wiki.example.com",
        sign_ins: told(read === 0 ? "telling" : "told", read === 0 ? "No answer yet." : null),
      }),
      leftApp("Grafana", { ...signed, sign_ins: told("not_told", "It answered with 500.") }),
      leftApp("Old orders", { ...signed, is_here: false, access: [], front_check: true }),
      leftApp("Status page", { account: "done_by_something_newer" as never }),
      // Where Hallkeep looks after the accounts: one that is closed, and one that waits.
      leftApp("Books", { account: "closed", account_closed_at: now }),
      leftApp("Chat", {
        account: "waits_for_person",
        account_notes: [
          {
            code: "waits_for_yes",
            detail: "Their account there is open until somebody says yes.",
            fix: 'Look at who waits with "GET /api/v1/organizations/a/apps/chat/provisioning/waiting".',
          },
        ],
      }),
      ...unused,
    ],
    keys: [
      {
        id: crypto.randomUUID(),
        is_yours: false,
        agent: { id: crypto.randomUUID(), name: "deployer" },
        line: null,
        ticked: null,
      },
    ],
    requests: [
      {
        id: crypto.randomUUID(),
        agent: { id: crypto.randomUUID(), name: "deployer" },
        asked_at: now,
      },
    ],
    invitations: [
      { id: crypto.randomUUID(), address: "sam@example.com", line: null, ticked: null },
    ],
    files: [
      { file: "hallkeep.toml", in_effect: true, planned_at: null, line: null, ticked: null },
    ],
    logins: [
      {
        id: crypto.randomUUID(),
        title: "Northwind account",
        sign_in_address: "https://sso.example.com/in",
        certificates: ["3F:0A", "5C:11"],
        server: null,
        line: null,
        ticked: null,
      },
      {
        id: crypto.randomUUID(),
        title: "Partner account",
        sign_in_address: null,
        certificates: [],
        server: {
          issuer: "https://login.example.com",
          set_up: "by_them",
          client_set: "by_somebody_else",
        },
        line: null,
        ticked: null,
      },
      {
        id: crypto.randomUUID(),
        title: "Old account",
        sign_in_address: null,
        certificates: [],
        server: {
          issuer: "https://old.example.com",
          set_up: "not_known",
          client_set: "not_known",
        },
        line: null,
        ticked: null,
      },
    ],
    files_unknown: ["old.toml"],
    unread: ["keys", "files", "something_newer"] as never,
  });
  await changed(page, ana, report);

  await page.goto(`${home}/people?open=leaving.${ana}`);
  const page_ = beside(page);
  await expect(page_).toContainText(
    "Ends at once: their membership, 235 apps, 2 groups, 1 key, 1 invitation",
  );
  await expect(page_).toContainText(
    "Hallkeep could not read which keys stop and a part of this in time, so there may be more.",
  );
  await expect(page_).toContainText("1 request of deployer that waits for a yes is over.");
  await expect(page_).toContainText("Making new keys for what runs with those of deployer.");
  await expect(page_).toContainText("Taking them out of hallkeep.toml");
  await expect(page_).toContainText("Looking in old.toml for them");
  await expect(page_).toContainText(
    "Looking at what they put into Northwind account and Partner account: it may still be in their hands.",
  );
  await expect(page_).toContainText("Finding out whose server Old account leads to: Hallkeep does not");
  // Where Hallkeep will ask first, it does not say that it closes.
  await expect(page_).toContainText("Their accounts in Chat stay open until somebody says yes");
  await expect(page_).not.toContainText("Hallkeep closes their accounts");
  await shown(page, "leaving-all");
  await page.getByRole("button", { name: "Yes, end Ana Duarte's membership" }).click();

  await expect(page_.getByRole("heading", { level: 1 })).toHaveText("Ana Duarte is out");
  await expect(page_).toContainText("so there may be more.");
  const waiting = page_.locator(".waiting");
  await expect(waiting).toContainText("Hallkeep is still telling it that they are out. The last try");
  await expect(waiting).toContainText(
    "Hallkeep could not tell it that they are out, and has given up: It answered with 500.",
  );
  await expect(waiting).toContainText("Its proxy turns away the sign-ins that ended, at the next request.");
  await expect(waiting).toContainText("It is not among the apps here any more.");
  await expect(waiting).toContainText("Look there.");
  await expect(waiting).toContainText("Hallkeep closed their account there today at");
  await expect(waiting).toContainText("waits for somebody's yes.");
  await expect(waiting).toContainText("Their account there is open until somebody says yes.");
  await expect(waiting).not.toContainText("/api/");
  // Whoever still waits stands first, and what is closed comes after what is left to do.
  await expect(waiting.locator("li").first()).toContainText("Chat");
  await expect(page_).toContainText("230 more that they could open. No sign-in of theirs");
  await expect(page_).toContainText("hallkeep.toml still names them");
  await expect(page_).toContainText("Hallkeep does not know who is named in old.toml. Look in it.");
  await expect(page_).toContainText("The invitation they sent to sam@example.com");
  await expect(page_).toContainText(
    "Northwind account is on, and rests on 2 certificates and the address where people sign in that they put there.",
  );
  await expect(page_).toContainText(
    "Partner account is on, and leads to https://login.example.com. They set it up. Whoever runs that server decides",
  );
  await expect(page_).toContainText("Hallkeep does not know who set it up. Whoever runs that server");
  await expect(page_).toContainText("If it is theirs, or nobody can say, turn the login off on its page");
  await expect(page_.getByRole("button", { name: "Open the login" })).toHaveCount(3);
  await expect(page_).toContainText("A key that they made, of deployer, no longer works.");
  await expect(page_).toContainText(/may give whoever has ana\.duarte@example\.com next the old account/);
  await expect(page_).toContainText("1 request of deployer that still waited for a yes. Nothing");
  // It is read again while an app is being told, and says how that went.
  await expect(waiting).toContainText("Hallkeep told it today at", { timeout: 15_000 });
  await expect(waiting).not.toContainText("still telling");
  await shown(page, "left-all");

  // What is printed is the report with all of it open, and nothing around it.
  await page.evaluate(() => {
    window.print = () => {
      window.dispatchEvent(new Event("beforeprint"));
    };
  });
  const last = page_.locator("details li").filter({ hasText: "App App 229" });
  await expect(last).toBeHidden();
  await page.getByRole("button", { name: "Print this report" }).click();
  await expect(last).toBeVisible();
  // Paper is read on another day, and by somebody else.
  await expect(page_).toContainText(/Ended on \d+ \w+ \d{4} at \d\d:\d\d by /);
  await expect(page_).toContainText(/Hallkeep told it on \d+ \w+ \d{4} at/);
  await expect(page_).not.toContainText(/\btoday\b|\bby you\b/);
  const zone = await page.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone);
  await expect(page_).toContainText(`The times here are in the time zone ${zone}.`);
  await page.emulateMedia({ media: "print", colorScheme: "dark" });
  await expect(page.getByRole("button", { name: "Print this report" })).toBeHidden();
  await expect(page.getByRole("navigation").first()).toBeHidden();
  await expect(page_).toContainText("so there may be more.");
  await expect(page.locator(".leaf:has(.report)")).toHaveCSS("position", "static");
  await page.screenshot({ path: test.info().outputPath("printed.png"), fullPage: true });
  // A box of these that crosses a page is printed with lines over each other.
  const boxes = page.locator(".leaf-inner:has(.report), .leaf-inner:has(.report) *:visible");
  const cut = await boxes.evaluateAll((all) =>
    all
      .filter((one) => one.getBoundingClientRect().height > 200)
      .filter((one) => /flex|grid/.test(getComputedStyle(one).display))
      .map((one) => `${one.tagName} ${one.className}`),
  );
  expect(cut).toEqual([]);
  await page.emulateMedia({ media: null, colorScheme: null });
  await page.evaluate(() => window.dispatchEvent(new Event("afterprint")));
  await expect(last).toBeHidden();
  await expect(page_).toContainText("Ended today at");
  await expect(page_).not.toContainText("in the time zone");
  // To look at: what Chromium really prints.
  for (const format of ["A4", "Letter"]) {
    await page.pdf({ path: test.info().outputPath(`report-${format}.pdf`), format });
  }
});

test("what could not be read is not said to be nothing", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await changed(page, ana, () => ({
    apps: [
      leftApp("Notes", {
        is_here: null,
        access: [],
        front_check: null,
        sign_ins: { state: "unknown", at: null, why: null },
      }),
    ],
    log_since: null,
    unread: ["access", "apps_opened", "sign_ins"],
  }));

  await page.goto(`${home}/people?open=leaving.${ana}`);
  const page_ = beside(page);
  await page_.getByText("Ends at once:").click();
  await expect(page_).toContainText("Hallkeep could not read what they can open.");
  await expect(page_).not.toContainText("They can open no app.");
  await page.getByRole("button", { name: "Yes, end Ana Duarte's membership" }).click();

  const waiting = page_.locator(".waiting");
  await expect(waiting).toContainText("Hallkeep could not read whether they signed in to it.");
  await expect(waiting).toContainText("Hallkeep could not read whether it was told");
  await expect(waiting).toContainText("Hallkeep could not read whether it is still among the apps");
  await expect(page_).not.toContainText("No sign-in of theirs");

  await page.unrouteAll();
  await changed(page, ana, () => ({ apps: [], unread: ["access"] }));
  await page.reload();
  await expect(page_).toContainText("Hallkeep could not read whether there is an app left");
  await expect(page_).not.toContainText("No sign-in of theirs");
});

/** A second owner who can sign in, so that the first one may leave. */
const anotherOwner = async (browser: Browser, hallkeep: Hallkeep) => {
  hallkeep.manage();
  await hallkeep.agentsWaitForNobody();
  hallkeep.run("person", "invite", "kim@example.com", "--role", "owner");
  await joins(browser, hallkeep, "kim@example.com", "Kim Lund");
};

test("leaving yourself, what is left is left for somebody else", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  const { home } = await northwind(hallkeep, page);
  const [owner] = await hallkeep.database`
    SELECT id FROM memberships WHERE address = 'robin@example.com'`;
  await anotherOwner(browser, hallkeep);
  await changed(page, owner?.id as string, () => ({
    keys: [
      {
        id: crypto.randomUUID(),
        is_yours: false,
        agent: { id: crypto.randomUUID(), name: "deployer" },
        line: null,
        ticked: null,
      },
    ],
    files: [
      {
        file: "hallkeep.toml",
        in_effect: false,
        planned_at: new Date().toISOString(),
        line: null,
        ticked: null,
      },
    ],
  }));
  await page.goto(`${home}/people?open=leaving.${owner?.id}`);
  await expect(beside(page)).toContainText("Left for somebody else");
  await expect(beside(page)).toContainText(
    "Somebody has to make new keys for what runs with those of deployer.",
  );
  await expect(beside(page)).toContainText(
    "Somebody has to take you out of hallkeep.toml before a text that names you is applied.",
  );
  await expect(beside(page)).toContainText("End your membership now?");
  await expect(page.getByRole("button", { name: "Yes, end my membership" })).toBeVisible();
  // The question has the accent also on a page that was gone to by its address.
  await expect(beside(page).locator(".waiting")).not.toHaveCSS(
    "background-color",
    "rgba(0, 0, 0, 0)",
  );
  await shown(page, "leaving-yourself");
});

test("the report names the files as Hallkeep knows them", async ({ hallkeep, device: _, page }) => {
  const { home, people } = await northwind(hallkeep, page);
  hallkeep.manage();
  const path = test.info().outputPath("practice.toml");
  const planned = async (members: string) => {
    await writeFile(path, `[groups.front-desk]\nmembers = [${members}]\n`);
    return JSON.parse(hallkeep.run("plan", path, "--json")).id as string;
  };
  hallkeep.run("apply", await planned('"ana.duarte@example.com"'));
  // A text that names somebody else too, which is planned and never applied.
  await planned('"ana.duarte@example.com", "jonas.weber@example.com"');

  await page.goto(`${home}/people?open=leaving.${people.get("Ana Duarte")}`);
  await expect(beside(page)).toContainText(
    "Taking them out of practice.toml: its next plan is refused while it names them.",
  );
  await page.goto(`${home}/people?open=leaving.${people.get("Jonas Weber")}`);
  await expect(beside(page)).toContainText(
    "Taking them out of practice.toml before a text that names them is applied.",
  );
  await page.getByRole("button", { name: "Yes, end Jonas Weber's membership" }).click();
  await expect(beside(page)).toContainText(
    /A text of practice\.toml that was planned today at \d\d:\d\d names them and was not applied\./,
  );

  // A line is ticked, stays so, and the tick is taken back.
  const box = page.getByRole("checkbox", { name: "Done: their name in practice.toml" });
  const by = /Ticked as done by you, today at \d\d:\d\d\./;
  await box.focus();
  await page.keyboard.press("Space");
  await expect(beside(page)).toContainText(by);
  await expect(box).toBeChecked();
  await page.reload();
  await expect(box).toBeChecked();
  await expect(beside(page)).toContainText(by);
  await shown(page, "left-ticked");
  await page.evaluate(() => window.dispatchEvent(new Event("beforeprint")));
  await expect(beside(page)).toContainText(
    /Ticked as done by Robin Vega, on \d+ \w+ \d{4} at \d\d:\d\d\./,
  );
  await page.evaluate(() => window.dispatchEvent(new Event("afterprint")));
  await box.click();
  await expect(box).not.toBeChecked();
  await expect(beside(page)).not.toContainText("Ticked as done");
  await expect(box).toBeFocused();

  // The command ticks the same line, with a key, and the page names the agent of the key.
  const jonas = people.get("Jonas Weber") as string;
  hallkeep.run("person", "tick", jonas, "file:practice.toml");
  await page.reload();
  await expect(box).toBeChecked();
  await expect(beside(page)).toContainText(/Ticked as done by owner, today at/);
});

/** Has the writing of every report take longer than Hallkeep waits for it. */
const unwritten = async (hallkeep: Hallkeep) => {
  await hallkeep.database`CREATE FUNCTION slowly() RETURNS trigger LANGUAGE plpgsql
    AS 'BEGIN PERFORM pg_sleep(2); RETURN NEW; END'`;
  await hallkeep.database`CREATE TRIGGER slowly BEFORE INSERT ON departures
    FOR EACH ROW EXECUTE FUNCTION slowly()`;
};

test("a report that could not be written is kept where it came, and said to be the only one", async ({
  hallkeep,
  device: _,
  page,
  context,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await unwritten(hallkeep);
  const address = `${home}/people?open=person.${people.get("Ana Duarte")}`;
  await page.goto(`${home}/people?open=leaving.${people.get("Ana Duarte")}`);
  await page.getByRole("button", { name: "Yes, end Ana Duarte's membership" }).click();

  const only = "Hallkeep could not write this report down. This page has the only copy";
  await expect(beside(page)).toContainText(only);
  await expect(beside(page)).toContainText("Left to do by hand");
  await expect(beside(page)).not.toContainText("This report can be opened until");
  await shown(page, "left-only");
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await beside(page).getByRole("button", { name: "Copy the report" }).click();
  const copied = JSON.parse(await page.evaluate(() => navigator.clipboard.readText()));
  expect(copied.person.address).toBe("ana.duarte@example.com");
  // It is there after a look elsewhere and after loading the page again.
  await page.goto(`${home}/people`);
  await page.goto(address);
  await expect(beside(page)).toContainText(only);

  // Another tab has no copy, and says that there is none.
  const other = await context.newPage();
  await other.goto(address);
  await expect(beside(other)).toContainText("there is no report on it");
  await expect(beside(other)).toContainText("The audit log has what they were given");
});

test("whoever leaves themselves is not sent away from the only copy of the report", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  // It waits until the console reads again, beside what every test here takes.
  test.setTimeout(60_000);
  const { home } = await northwind(hallkeep, page);
  const [owner] = await hallkeep.database`
    SELECT id FROM memberships WHERE address = 'robin@example.com'`;
  await anotherOwner(browser, hallkeep);
  await unwritten(hallkeep);
  await page.goto(`${home}/people?open=leaving.${owner?.id}`);
  await page.getByRole("button", { name: "Yes, end my membership" }).click();
  await expect(beside(page)).toContainText("You are out of Northwind Dental.");
  await expect(beside(page)).toContainText("This page has the only copy");
  await expect(beside(page).getByRole("button", { name: "Copy the report" })).toBeVisible();
  // Looked at again after a while, when the console would find that they are no longer there.
  await page.waitForTimeout(5500);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  // Their sign-in is over with their membership, and the page can still be looked at first.
  await page.getByRole("button", { name: "Look at this page first" }).click();
  await expect(beside(page)).toContainText("This page has the only copy");
  await page.getByRole("button", { name: "I have kept it, go on" }).click();
  await expect(page).toHaveURL(/\/(apps|sign-in)$/);
});

test("who may not read the log is told so, and whoever is back is not said to be out", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await ask(page, hallkeep, "DELETE", `/people/${ana}`);
  // Every role that reads the console reads the log too, so the answer about oneself is changed.
  await page.route("**/api/v1/me", async (route) => {
    const answer = await route.fetch();
    const me = await answer.json();
    for (const one of me.organizations) {
      one.permissions = one.permissions.filter((may: string) => may !== "read_audit_log");
    }
    await route.fulfill({ response: answer, json: me });
  });
  await page.goto(`${home}/people?open=person.${ana}`);
  await expect(beside(page)).toContainText("They can no longer sign in");
  await expect(beside(page)).toContainText("only someone who may read the audit log here can open");
  await expect(beside(page)).not.toContainText("Left to do by hand");

  await page.unrouteAll();
  await changed(page, ana, (report) => ({
    person: { ...report.person, is_here: true, back_since: new Date().toISOString() },
  }));
  await page.reload();
  await expect(beside(page)).toContainText("They are here again, since today at");
  await expect(beside(page)).not.toContainText("They can no longer sign in");
});

test("nobody is told to remove an account that they may use, or that could not be read", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await ask(page, hallkeep, "DELETE", `/people/${ana}`);
  const now = new Date().toISOString();
  const apps = [leftApp("Wiki", { last_opened_at: now }), leftApp("Books")];
  const remove = /Remove their account there/;
  await changed(page, ana, () => ({ apps, unread: [] }));
  await page.goto(`${home}/people?open=person.${ana}`);
  await expect(beside(page)).toContainText(remove);

  await page.unrouteAll();
  await changed(page, ana, () => ({ apps, unread: ["accounts"] }));
  await page.reload();
  await expect(beside(page)).toContainText("it may be one that they keep. Look there, and ask them");
  await expect(beside(page)).toContainText("Ask them about theirs before that address is invited again");
  await expect(beside(page)).not.toContainText("Close it there");
  await expect(beside(page)).not.toContainText(remove);
  await shown(page, "left-unread-accounts");

  await page.unrouteAll();
  await changed(page, ana, (report) => ({
    apps,
    unread: [],
    person: { ...report.person, is_here: true, back_since: now },
  }));
  await page.reload();
  await expect(beside(page)).toContainText("They may use their account there again. Ask them before");
  await expect(beside(page)).not.toContainText(remove);
  await expect(beside(page)).not.toContainText("next the old account");
  await shown(page, "left-and-back");
});

test("a date that was held is the last owner's to take back, and nobody's with another owner", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const me = await (await page.request.get(`${hallkeep.address}/api/v1/me`)).json();
  const id = me.organizations[0].caller_id as string;
  let others: unknown[] = [];
  await page.route(`**/people/${id}`, async (route) => {
    const answer = await route.fetch();
    const person = await answer.json();
    const by = { kind: "person", id: crypto.randomUUID(), name: "Kim Park" };
    const leaving = { at: new Date().toISOString(), by, held: true, own: false };
    await route.fulfill({ response: answer, json: { ...person, leaving } });
  });
  // What would end is asked of somebody who may leave: this is the only owner, whom Hallkeep refuses it.
  const ana = people.get("Ana Duarte") as string;
  await page.route(`**/people/${id}/departure*`, async (route) => {
    const url = route.request().url().replace(id, ana);
    await route.fulfill({ response: await route.fetch({ url }) });
  });
  await page.route("**/people?*role=owner*", async (route) => {
    const answer = await route.fetch();
    const list = await answer.json();
    await route.fulfill({ response: answer, json: { ...list, items: [...list.items, ...others] } });
  });
  await page.goto(`${home}/people?open=person.${id}`);
  const back = page.getByRole("button", { name: "Take the date back" });
  await expect(back).toBeVisible();
  const onDate = page.getByRole("radio", { name: "On a date" });
  await page.goto(`${home}/people?open=leaving.${id}`);
  await expect(onDate).toBeVisible();
  await page.goto(`${home}/people?open=person.${id}`);
  others = [{ id: crypto.randomUUID(), name: "Kim Park" }];
  await page.reload();
  await expect(beside(page)).toContainText("Somebody else set this date, so you cannot take it back");
  await expect(back).toBeHidden();
  await page.goto(`${home}/people?open=leaving.${id}`);
  await expect(beside(page)).toContainText("End your membership now?");
  await expect(onDate).toBeHidden();
});

test("a person's page does not tell which addresses they have elsewhere", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const id = people.get("Ana Duarte") ?? "";
  const opened = async (told: Record<string, unknown>) => {
    const details = {
      app: { id, name: "wiki", title: "Wiki" },
      scopes: ["openid", "email"],
      ...told,
    };
    await hallkeep.database`INSERT INTO audit_log
        (id, organization_id, kind, actor, actor_id, actor_name, details)
      SELECT uuidv7(), organization_id, 'app_opened', 'person', id, name, ${details}
      FROM memberships WHERE id = ${id}`;
    await page.goto(`${home}/people?open=person.${id}`);
    await page.reload();
    await expect(beside(page)).toContainText("The last app they opened was Wiki");
    return (await beside(page).innerText()).match(/^.*(told no address|not said yet).*$/m)?.[0];
  };
  expect(await opened({ email: "told" })).toBeUndefined();
  expect(await opened({ email: "not_shown" })).toContain(
    "they had not shown that the one here is theirs",
  );
  const notSaid = await opened({ email: "not_said" });
  expect(notSaid).toContain("they have not said yet that the address here is theirs");
  // What an older version wrote says whether it was told, and is not shown either way.
  expect(await opened({ without: [] })).toBe(notSaid);
  expect(await opened({ without: ["email"] })).toBe(notSaid);
});

test("an owner takes out the name of somebody who left long ago, and reads what that keeps first", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const ana = people.get("Ana Duarte") as string;
  await ask(page, hallkeep, "DELETE", `/people/${ana}`);
  await page.goto(`${home}/people?open=person.${ana}`);
  await expect(beside(page)).toContainText("can be taken out from");
  await expect(beside(page).getByRole("button", { name: /Take out the name/ })).toHaveCount(0);

  // As if they had left a month ago, and had been moved here from another server.
  await hallkeep.database.begin(async (sql) => {
    await sql`SET LOCAL session_replication_role = replica`;
    await sql`UPDATE memberships SET ended_at = now() - interval '31 days',
      last_ended_at = now() - interval '31 days' WHERE id = ${ana}`;
    await sql`INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there,
        name_there, was_made)
      SELECT organization_id, id, person_id, 'authentik', 'ana-1', 'ana', false
      FROM memberships WHERE id = ${ana}`;
  });
  await page.reload();
  await beside(page).getByRole("button", { name: "Take out the name of Ana Duarte" }).click();
  await expect(beside(page)).toContainText("This cannot be taken back.");
  await expect(beside(page)).toContainText("The server that they were moved from knew them as ana.");
  await expect(beside(page)).toContainText("somebody new with such a name would come into their account");
  await shown(page, "name-out-question");

  await beside(page).getByRole("button", { name: "Yes, take out the name of Ana Duarte" }).click();
  await expect(beside(page)).toContainText("Their name and address were taken out today at");
  await expect(beside(page)).toContainText("Somebody who left");
  await expect(beside(page)).not.toContainText("Ana Duarte");
  await expect(beside(page)).not.toContainText("removed@invalid");
  await expect(beside(page).getByRole("button", { name: "Invite them again" })).toHaveCount(0);
  await shown(page, "name-out-done");

  await page.getByRole("checkbox", { name: /left/ }).check();
  await expect(page.getByRole("main")).toContainText("somebody who left");
  await expect(page.getByRole("main")).not.toContainText("removed@invalid");
});
