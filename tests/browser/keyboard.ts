// What can be pressed or filled in on a page is reached with Tab alone, and is seen to have the focus.

import type { Page } from "@playwright/test";
import { expect } from "./hallkeep.ts";

/** `within` leaves out what stands around the part that is looked at, as the console's frame does. */
export async function byKeyboard(page: Page, where: string, within = "body") {
  const { all, pressed } = await page.evaluate((within) => {
    const controls = "a[href], button, input:not([type=hidden]), select, textarea, summary";
    const shown = [...document.querySelectorAll<HTMLElement>(controls)].filter((one) =>
      one.checkVisibility(),
    );
    // Tab stops once in a group of radio buttons, and the arrows go on from there.
    const all = shown
      .filter((one) => one.closest(within) !== null)
      .map((one, at) => {
        const radio = one instanceof HTMLInputElement && one.type === "radio";
        one.dataset.reach = radio ? `group ${one.name}` : `${at} ${one.outerHTML.slice(0, 80)}`;
        return one.dataset.reach;
      });
    return { all, pressed: shown.length };
  }, within);
  const reached = new Set<string>();
  const unseen: string[] = [];
  // Twice around, wherever the page had put the focus.
  for (let tabs = 0; tabs < 2 * pressed + 4; tabs++) {
    await page.keyboard.press("Tab");
    const focused = await page.evaluate(() => {
      const one = document.activeElement as HTMLElement | null;
      if (!one?.dataset.reach) return null;
      // A radio button can be shown by what is around it.
      const ringed = [one, one.closest("label"), one.closest("li")].some((part) => {
        if (!part) return false;
        const { outlineStyle, boxShadow } = getComputedStyle(part, null);
        const after = getComputedStyle(part, "::after").outlineStyle;
        return outlineStyle !== "none" || boxShadow !== "none" || after !== "none";
      });
      return { name: one.dataset.reach, ringed };
    });
    if (!focused) continue;
    reached.add(focused.name);
    if (!focused.ringed) unseen.push(focused.name);
  }
  expect([...new Set(all)].filter((one) => !reached.has(one)), `${where}: not reached`).toEqual([]);
  expect([...new Set(unseen)], `${where}: focus not seen`).toEqual([]);
}
