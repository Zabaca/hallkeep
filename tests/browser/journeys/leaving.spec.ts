// A colleague leaves: found by the line, ended with one press after reading what ends, and out.

import { App } from "../app.ts";
import { beside, northwind } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

for (const { width, scheme } of WAYS) {
  test(`a colleague leaves, at ${width} px in ${scheme}`, async ({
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
    hallkeep.run("app", "change", "time-clock", "--title", "Time clock", "--offline-access", "true");
    hallkeep.run("access", "grant", "--app", "time-clock", "--group", "everyone");
    app.scope = "openid profile email offline_access";
    hallkeep.run("person", "invite", "lena@example.com", "--group", "everyone");
    const lena = await Person.another(browser, complaints, 360, scheme);
    await lena.joins(hallkeep, "lena@example.com", "Lena Ortiz");
    await lena.page.goto(app.address);
    await expect(lena.page.locator("body")).toContainText("Hello Lena Ortiz");
    expect(await app.refresh()).toBe(200);

    await page.goto(home);
    const line = page.getByRole("combobox", { name: "Find something, or say what you want done" });
    await robin.type(line, "lena is leaving");
    await robin.choose(page.getByRole("option", { name: /Lena Ortiz is leaving/ }));
    await expect(beside(page)).toContainText("Ends at once: their membership");
    await robin.see("what-ends");
    await robin.press(page.getByRole("button", { name: "Yes, end Lena Ortiz's membership" }));
    const report = beside(page);
    await expect(report.getByRole("heading", { level: 1 })).toHaveText("Lena Ortiz is out");
    await expect(report.getByText("They can no longer sign in")).toBeFocused();
    await expect(report).toContainText("Their sign-in to Hallkeep itself stays theirs");
    await robin.see("report");

    // What renews for the app does not any more, and her phone is signed out.
    expect(await app.refresh()).toBe(400);
    await lena.page.goto(`${hallkeep.address}/apps`);
    await expect(lena.page.getByRole("button", { name: "Use your passkey" })).toBeVisible();
    await lena.page.goto(app.address);
    await lena.press(lena.page.getByRole("button", { name: "Use your passkey" }));
    await expect(lena.page.getByRole("heading", { level: 1 })).toHaveText(
      "You do not have access to Time clock",
    );
    await expect(lena.page.locator("body")).not.toContainText("Hello Lena Ortiz");
    await lena.see("after-leaving");
    app.stop();
  });
}
