// Somebody at a browser of their own, with a passkey in it, as each journey has them. It goes by what
// stands on the page: what a person would press, by the words they would read.

import type { Browser, BrowserContext, Locator, Page } from "@playwright/test";
import { held } from "../console.ts";
import { expect, type Hallkeep, listen, test } from "../hallkeep.ts";
import { focused, listenForSpeech, write } from "./said.ts";

export type Scheme = "light" | "dark";

/** Every journey is walked at a phone's width and a desk's, light and dark. */
export const WAYS = ([360, 1440] as const).flatMap((width) =>
  (["light", "dark"] as const).map((scheme) => ({ width, scheme })),
);

/**
 * How a press is made: by the mouse; by Enter on the thing, in WebKit, where Playwright's mouse lands
 * elsewhere than where it is aimed; or, in the project `keyboard`, by Tab from wherever the focus is,
 * as somebody does who has no mouse and no sight of the page.
 */
type Hand = "mouse" | "enter" | "keyboard";

export class Person {
  /** What they are called in what is written down. */
  name = "Robin";

  private constructor(
    public page: Page,
    private readonly width: number,
    private readonly scheme: Scheme,
    private readonly hand: Hand,
  ) {}

  /** At the test's own browser. */
  static async at(page: Page, width: number, scheme: Scheme): Promise<Person> {
    await page.context().credentials.install();
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
    const project = test.info().project.name;
    const hand = project === "keyboard" ? "keyboard" : project === "webkit" ? "enter" : "mouse";
    const person = new Person(page, width, scheme, hand);
    if (hand === "keyboard") await listenForSpeech(page.context(), () => person.name);
    return person;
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
    const person = await Person.at(page, width, scheme);
    person.name = "Lena";
    return person;
  }

  /** Tab, or for an entry of a menu the arrow, until the focus is on `target`. */
  private async reach(target: Locator) {
    await expect(target).toBeVisible();
    const role = await target.getAttribute("role");
    const key = role === "menuitem" ? "ArrowDown" : "Tab";
    // Held by itself: while the one line's list is open, the rest of the page is hidden from roles.
    const thing = (await target.elementHandle())!;
    const there = () => thing.evaluate((one) => one === document.activeElement);
    for (let stops = 0; stops < 150; stops++) {
      if (await there()) {
        write(`${this.name} reaches, ${stops} ${key} on: ${await focused(this.page)}`);
        return;
      }
      await this.page.keyboard.press(key);
    }
    throw new Error(`${key} does not reach ${target}`);
  }

  private async after(what: string) {
    // What the press started has had time to draw and to be spoken.
    await expect(this.page.locator("[aria-busy=true]")).toHaveCount(0);
    await this.page.waitForTimeout(300);
    try {
      write(`  ${what}; then the focus is on ${await focused(this.page)}`);
    } catch {
      // Another page came while it was looked at.
      write(`  ${what}; then another page comes`);
    }
  }

  async press(target: Locator) {
    // A page shows its buttons before its scripts are there, and a passkey button does nothing without them.
    await expect(target).toBeVisible();
    await this.page.waitForLoadState("load");
    if (this.hand === "keyboard") {
      await this.reach(target);
      // As a click waits by itself: in a list that has just changed, no button takes a press for a moment.
      await expect(target).toBeEnabled();
      await this.page.keyboard.press("Enter");
      return this.after("Enter");
    }
    await expect(target).toBeVisible();
    await expect(target).toBeEnabled();
    if (this.hand === "enter") await target.press("Enter");
    else await target.click();
  }

  async type(field: Locator, text: string) {
    if (this.hand === "keyboard") {
      await this.reach(field);
      await this.page.keyboard.type(text);
      write(`  types ${text}`);
    } else await field.fill(text);
    // Said here, and not by what is pressed later, when a field did not take what was typed.
    await expect(field).toHaveValue(text);
  }

  /** One of the entries under the one line, which keeps the keyboard where one types. */
  async choose(option: Locator) {
    await expect(option).toBeVisible();
    if (this.hand === "mouse") return option.click();
    const line = this.page.getByRole("combobox");
    const id = await option.getAttribute("id");
    for (let i = 0; i < 20; i++) {
      await line.press("ArrowDown");
      if ((await line.getAttribute("aria-activedescendant")) !== id) continue;
      if (this.hand !== "keyboard") return line.press("Enter");
      write(`${this.name} picks, ${i + 1} ArrowDown on: ${(await option.ariaSnapshot()).split("\n")[0]}`);
      await line.press("Enter");
      return this.after("Enter");
    }
    throw new Error("the keyboard does not reach that entry");
  }

  async tick(target: Locator) {
    await expect(target).toBeAttached();
    // Of a choice with one chosen, Tab comes to that one only, and the arrows go from there.
    const name = await target.getAttribute("name");
    const chosen = this.page.locator(`input[type=radio][name="${name}"]:checked`);
    if (this.hand === "keyboard" && (await chosen.count()) === 1 && !(await target.isChecked())) {
      return this.pick(target, chosen);
    }
    if (this.hand === "keyboard") {
      await this.reach(target);
      await this.page.keyboard.press("Space");
      return this.after("Space");
    }
    if (this.hand === "enter") await target.press("Space");
    else await target.check();
  }

  private async pick(radio: Locator, chosen: Locator) {
    await this.reach(chosen);
    for (let i = 0; i < 20 && !(await radio.isChecked()); i++) {
      await this.page.keyboard.press("ArrowDown");
    }
    await expect(radio).toBeChecked();
    return this.after("ArrowDown");
  }

  /** What is on the screen now is held to what every screen is held to. */
  async see(name: string) {
    await held(this.page, name, `${this.width}-${this.scheme}-${test.info().project.name}`);
    if (this.hand === "keyboard") {
      write(`\n== ${this.name} is at ${name}: "${await this.page.title()}"`);
      write(await this.page.locator("body").ariaSnapshot());
    }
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
    await this.type(this.page.getByLabel("Your name"), name);
    await this.press(this.page.getByRole("button", { name: "Make your passkey" }));
    await expect(this.page).toHaveURL(/\/apps$/);
  }
}
