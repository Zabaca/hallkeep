// An app that does not work, found by the number on the page and mended: first an address that it
// does not have here, then somebody who was not let in.

import { App } from "../app.ts";
import { ask, beside, northwind } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

for (const { width, scheme } of WAYS) {
  test(`an app that does not work is found and mended at ${width} px in ${scheme}`, async ({
    hallkeep,
    page,
    browser,
    complaints,
  }) => {
    // Robin's passkey is there before the organization is made.
    const robin = await Person.at(page, width, scheme);
    const { home } = await northwind(hallkeep, page);
    hallkeep.manage();
    const app = await App.listen();
    // Added with a path that it does not use.
    const made = await ask<{ settings: { issuer: string; client_id: string; client_secret: string } }>(
      page,
      hallkeep,
      "POST",
      "/apps",
      { name: "metrics", title: "Metrics", oidc: { redirect_addresses: [`${app.address}/back`] } },
    );
    app.use(made.settings);
    hallkeep.run("person", "invite", "lena@example.com");
    const lena = await Person.another(browser, complaints, 360, scheme);
    await lena.joins(hallkeep, "lena@example.com", "Lena Ortiz");

    /** The number that the page asks her to give to whoever helps. */
    const told = async () => {
      const shown = await lena.page.getByText("give them this number").innerText();
      return /[0-9A-Z]{4}-[0-9A-Z]{4}/.exec(shown)?.[0] ?? "";
    };
    /** Robin types it into the one line, and is shown what stopped her. */
    const lookUp = async (number: string) => {
      await page.goto(home);
      await robin.type(page.getByRole("combobox"), number);
      await robin.choose(page.getByRole("option", { name: /was not/ }));
      await robin.press(page.getByRole("button", { name: "Why it stopped, and how to mend it" }));
    };

    await lena.page.goto(app.address);
    await expect(lena.page.getByRole("heading", { level: 1 })).toHaveText(
      "This app cannot sign you in yet",
    );
    await lena.see("wrong-address");
    await lookUp(await told());
    await expect(page.getByText("They differ only in the path.")).toBeVisible();
    await robin.see("explained-address");
    await robin.press(page.getByRole("button", { name: "Allow this address" }));
    // Lena was given no access either, which would stop her next: its button is there at once.
    await expect(page.getByText("One more thing stands in the way.")).toBeVisible();
    await expect(page.getByRole("button", { name: "Give Lena Ortiz access" })).toBeVisible();

    await lena.page.goto(app.address);
    await expect(lena.page.getByRole("heading", { level: 1 })).toHaveText(
      "You do not have access to Metrics",
    );
    await lena.see("no-access");
    await lookUp(await told());
    await expect(beside(page)).toContainText("Lena Ortiz");
    await robin.see("explained-access");
    await robin.press(page.getByRole("button", { name: "Give Lena Ortiz access" }));
    await expect(page.getByText("This is mended now. Open Metrics again.")).toBeVisible();

    await lena.page.goto(app.address);
    await expect(lena.page.locator("body")).toContainText("Hello Lena Ortiz");
    app.stop();
  });
}
