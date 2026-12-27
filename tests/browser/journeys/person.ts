// Somebody at a browser of their own, with a passkey in it, as each journey has them. It goes by what
// stands on the page: what a person would press, by the words they would read.

import type { Browser, BrowserContext, Locator, Page } from "@playwright/test";
import { held } from "../console.ts";
import { expect, type Hallkeep, listen, test } from "../hallkeep.ts";

export type Scheme = "light" | "dark";

/** Every journey is walked at a phone's width and a desk's, light and dark. */
export const WAYS = ([360, 1440] as const).flatMap((width) =>
  (["light", "dark"] as const).map((scheme) => ({ width, scheme })),
);

export class Person {
  private constructor(
    public page: Page,
    private readonly width: number,
    private readonly scheme: Scheme,
    /** WebKit, where Playwright's mouse lands elsewhere than where it is aimed. */
    private readonly keys: boolean,
  ) {}

  /** At the test's own browser. */
  static async at(page: Page, width: number, scheme: Scheme): Promise<Person> {
    await page.context().credentials.install();
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
    return new Person(page, width, scheme, test.info().project.name === "webkit");
  }

  /** Somebody else, on a browser that knows nothing. `complaints` is the test's list of what browsers
   * said was wrong. */
  static async another(
    browser: Browser,
    complaints: string[],
    width: number,
    scheme: Scheme,
  ): Promise<Person> {
    const context: BrowserContext = await browser.newContext({ hasTouch: width === 360 });
    const page = await context.newPage();
    listen(page, complaints);
    return Person.at(page, width, scheme);
  }

  async press(target: Locator) {
    await expect(target).toBeVisible();
    if (this.keys) await target.press("Enter");
    else await target.click();
  }

  /** One of the entries under the one line, which keeps the keyboard where one types. */
  async choose(option: Locator) {
    await expect(option).toBeVisible();
    if (!this.keys) return option.click();
    const line = this.page.getByRole("combobox");
    const id = await option.getAttribute("id");
    for (let i = 0; i < 20; i++) {
      await line.press("ArrowDown");
      if ((await line.getAttribute("aria-activedescendant")) === id) return line.press("Enter");
    }
    throw new Error("the keyboard does not reach that entry");
  }

  async tick(target: Locator) {
    await expect(target).toBeAttached();
    if (this.keys) await target.press("Space");
    else await target.check();
  }

  /** What is on the screen now is held to what every screen is held to. */
  async see(name: string) {
    await held(this.page, name, `${this.width}-${this.scheme}-${test.info().project.name}`);
    // On a phone the places stand beside the logo, not over it.
    const logo = this.page.locator(".bar .brand");
    const first = this.page.locator(".bar .nav > :first-child");
    if ((await first.count()) === 0) return;
    const [left, right] = [await logo.boundingBox(), await first.boundingBox()];
    expect(left!.x + left!.width, name).toBeLessThanOrEqual(right!.x);
  }

  /** Presses a link that opens in a new tab, and gives that tab. */
  async tab(target: Locator): Promise<Page> {
    const [tab] = await Promise.all([
      this.page.context().waitForEvent("page"),
      this.press(target),
    ]);
    return tab;
  }

  /** Opens the letter that invites them, makes a passkey, and is in. */
  async joins(hallkeep: Hallkeep, address: string, name: string) {
    await this.page.goto(await hallkeep.mailbox.invitation(address));
    await this.see("invitation");
    await this.page.getByLabel("Your name").fill(name);
    await this.press(this.page.getByRole("button", { name: "Make your passkey" }));
    await expect(this.page).toHaveURL(/\/apps$/);
  }
}
