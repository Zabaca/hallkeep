// The first hour of a new owner: from the link that the program printed to an app that signs them in
// and a colleague who is invited.

import { App } from "../app.ts";
import { beside, title } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

for (const { width, scheme } of WAYS) {
  test(`the first hour of a new owner at ${width} px in ${scheme}`, async ({
    hallkeep,
    page,
    complaints: _,
  }) => {
    const robin = await Person.at(page, width, scheme);
    const link = (name: string) => page.getByRole("link", { name, exact: true });
    const button = (name: string | RegExp) => page.getByRole("button", { name });

    await page.goto(await hallkeep.setupLink());
    await robin.see("setup");
    await robin.type(page.getByLabel("Your organization's name"), "Northwind Dental");
    await robin.type(page.getByLabel("Your name"), "Robin Vega");
    await robin.type(page.getByLabel("Your email address"), "robin@example.com");
    await robin.press(button("Make your passkey"));
    await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
    await expect(title(page)).toHaveText("Two things to do");
    await robin.see("home");

    // What Home says is owed first.
    await robin.press(link("Show that it is yours"));
    await robin.press(button("Send a code to it"));
    await robin.type(page.getByLabel("The six digits"), await hallkeep.mailbox.digits("robin@example.com"));
    await robin.press(button("This address is mine"));
    await expect(page.getByRole("status")).toContainText("The address is yours");
    // Said to whoever cannot see it.
    await expect(page.getByRole("status")).toBeFocused();
    await robin.see("address");
    await robin.press(link("My apps"));
    await robin.press(link("Go to the console"));
    await expect(page.getByRole("link", { name: "Show that it is yours" })).toHaveCount(0);

    // Somebody to work with.
    await robin.press(link("Add someone"));
    await robin.type(page.getByLabel("Email address"), "lena@example.com");
    await robin.see("add-someone");
    await robin.press(button("Send the invitation"));
    await expect(page.getByRole("heading", { name: "lena@example.com is invited" })).toBeVisible();
    await robin.see("invited");

    // An app, added with its name and address, and tried.
    const app = await App.listen("/login/generic_oauth");
    await page.goto(`${hallkeep.address}/console`);
    await robin.press(link("Add an app"));
    await robin.see("pick");
    await robin.press(button(/Any app with OpenID Connect/));
    await robin.type(page.getByLabel("What is it called?"), "Metrics");
    await robin.type(page.getByLabel("Its address"), app.address);
    await robin.tick(page.getByLabel("Yes", { exact: true }));
    await robin.see("add-app");
    await robin.press(button("Add the app"));
    await expect(beside(page).getByText("Metrics is added. Now connect it.")).toBeVisible();
    await robin.see("connect");
    const value = (label: string) => page.locator(`dl[aria-label="${label}"] .mono`).innerText();
    const secret = await page.locator(".secret-value code").innerText();
    app.use({
      issuer: await value("Issuer address"),
      client_id: await value("Client ID"),
      client_secret: secret,
    });
    await robin.press(button("I have saved it"));

    const trying = page.getByRole("link", { name: /^Open Metrics and sign in/ });
    const first = await robin.tab(trying);
    await expect(first.getByRole("heading", { level: 1 })).toBeVisible();
    await first.close();
    await expect(page.getByText("Metrics wants people sent back to")).toBeVisible();
    await robin.see("wrong-address");
    await robin.press(button("Allow it"));
    await expect(page.getByText("Done. Now open Metrics again.")).toBeVisible();
    const second = await robin.tab(page.getByRole("link", { name: /^Open Metrics again/ }));
    await expect(second.getByText("Hello Robin Vega")).toBeVisible();
    await second.close();
    await expect(page.getByText("You signed in to Metrics just now.")).toBeVisible();
    await robin.see("works");

    // Out, and in again with one touch.
    // On a phone, what is about oneself is under More.
    const own = width === 360 ? "More" : "Robin Vega";
    await robin.press(page.getByRole("button", { name: own, exact: true }));
    await robin.press(page.getByRole("menuitem", { name: "My apps, and signing out" }));
    await expect(page.getByRole("link", { name: "Metrics" })).toBeVisible();
    await robin.see("my-apps");
    await robin.press(button("Sign out"));
    await expect(page.getByRole("status")).toContainText("You are signed out of Hallkeep");
    await robin.see("signed-out");
    await robin.press(button("Use your passkey"));
    await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
    app.stop();
  });
}
