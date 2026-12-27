// A colleague is added, and joins on a phone: the letter, a passkey, an app, out and in again.

import { App } from "../app.ts";
import { beside, northwind, title } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

for (const { width, scheme } of WAYS) {
  test(`a colleague is added at ${width} px in ${scheme} and signs in on a phone`, async ({
    hallkeep,
    page,
    browser,
    complaints,
  }) => {
    // Robin's passkey is there before the organization is made.
    const robin = await Person.at(page, width, scheme);
    const { home } = await northwind(hallkeep, page);
    hallkeep.manage();
    const app = await App.add(hallkeep, "time-clock");
    hallkeep.run("app", "change", "time-clock", "--title", "Time clock");
    hallkeep.run("access", "grant", "--app", "time-clock", "--group", "everyone");
    await hallkeep.database`UPDATE apps SET launch_address = ${app.address} WHERE name = 'time-clock'`;
    const button = (name: string | RegExp) => page.getByRole("button", { name });

    await page.goto(home);
    await robin.press(page.getByRole("link", { name: "People", exact: true }));
    await expect(title(page)).toHaveText("7 people");
    await robin.see("people");
    await robin.press(button("Add someone"));
    await robin.type(page.getByLabel("Email address"), "lena@example.com");
    await robin.tick(page.getByRole("checkbox", { name: "Everyone at the practice" }));
    await robin.see("add-someone");
    await robin.press(button("Send the invitation"));
    await expect(page.getByRole("heading", { name: "lena@example.com is invited" })).toBeVisible();
    await robin.see("invited");

    // On her phone.
    const lena = await Person.another(browser, complaints, 360, scheme);
    await lena.joins(hallkeep, "lena@example.com", "Lena Ortiz");
    await lena.see("her-apps");
    await lena.press(lena.page.getByRole("link", { name: "Time clock" }));
    await expect(lena.page.locator("body")).toContainText("Hello Lena Ortiz");
    await lena.page.goto(`${hallkeep.address}/apps`);
    await lena.press(lena.page.getByRole("button", { name: "Sign out" }));
    await expect(lena.page.getByRole("status")).toBeFocused();
    await lena.see("signed-out");
    await lena.press(lena.page.getByRole("button", { name: "Use your passkey" }));
    await expect(lena.page).toHaveURL(`${hallkeep.address}/apps`);
    await lena.see("in-again");

    // And Robin sees that she is in.
    await page.goto(`${home}/people`);
    await expect(title(page)).toHaveText("8 people");
    await robin.type(page.getByLabel("Find by name or address"), "lena");
    // A press on a row while the list is being looked through is lost.
    await expect(title(page)).toHaveText("1 person found");
    await robin.press(button(/Lena Ortiz/));
    await expect(beside(page)).toContainText("The last app they opened was Time clock");
    await robin.see("her-page");
    app.stop();
  });
}
