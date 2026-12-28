// An app that trusts a certificate, from the list of apps to its own page, by whoever owns the place.

import { beside, northwind, title } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

for (const { width, scheme } of WAYS) {
  test(`an app that trusts a certificate is added at ${width} px in ${scheme}`, async ({
    hallkeep,
    page,
    complaints: __,
  }) => {
    const robin = await Person.at(page, width, scheme);
    const button = (name: string | RegExp) => page.getByRole("button", { name });
    // Long pages: from their top, or whatever the bar at the foot happens to cover is held too small.
    const see = async (name: string) => {
      await page.evaluate(() => window.scrollTo(0, 0));
      await robin.see(name);
    };
    const { home } = await northwind(hallkeep, page);
    await page.goto(`${home}/apps?open=new-app`);
    await robin.type(page.getByLabel("Which app is it?"), "slack");
    // Enter does nothing before the list has come.
    const list = page.getByRole("list", { name: "Apps that can be added" });
    await expect(list.getByRole("listitem").filter({ hasText: "Slack" }).first()).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(title(page)).toHaveText("Add Slack");
    await see("certificate-add");
    await robin.press(button("Make the certificate"));
    await expect(page.getByText("The certificate is made.")).toBeFocused();
    await robin.press(page.getByText("Show x.509 Certificate"));
    await see("certificate-there");
    await robin.type(page.getByLabel("Your workspace's name in its address"), "northwind-dental");
    await robin.press(button("Add Slack"));
    await expect(title(page)).toHaveText("Slack");
    await expect(beside(page).getByRole("heading", { name: "Put these into Slack" })).toBeVisible();
    await see("certificate-added");
    await robin.press(beside(page).locator("details.advanced > summary"));
    await expect(beside(page).getByLabel("How it is connected")).toBeVisible();
    await see("certificate-connected");
  });
}
