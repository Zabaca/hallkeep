// What cannot be taken back takes no press that was meant for the button which opened it.
import type { Locator, Page } from "@playwright/test";
import { expect, test, visit } from "./kit.ts";

const remove = (page: Page) => page.getByRole("button", { name: "Remove Notion", exact: true });
const yes = (page: Page) => page.getByRole("button", { name: "Yes, remove Notion" });

/** Scrolls until `opens` lies where `then` comes, which has to be in sight now, and gives that place. */
const lay = async (page: Page, opens: Locator, then: Locator, back: () => Promise<void>) => {
  const to = await then.boundingBox();
  await back();
  const from = await opens.boundingBox();
  if (to === null || from === null) throw new Error("one of the two is not there");
  const down = from.y + from.height / 2 - (to.y + to.height / 2);
  await page.evaluate((by) => window.scrollBy(0, by), down);
  const now = await opens.boundingBox();
  if (now === null) throw new Error("it is gone");
  const [x, y] = [Math.max(now.x, to.x) + 20, now.y + now.height / 2];
  expect(x).toBeLessThan(Math.min(now.x + now.width, to.x + to.width));
  expect(y).toBeGreaterThan(to.y);
  expect(y).toBeLessThan(to.y + to.height);
  // Under the bar at a phone's foot nobody can press it, and the test would press the bar.
  const isOnTop = await opens.evaluate(
    (one, [x, y]) => one.contains(document.elementFromPoint(x, y)),
    [x, y] as const,
  );
  expect(isOnTop, "the button that opens is what lies there").toBe(true);
  return [x, y] as const;
};

test.describe("on a phone", () => {
  // So narrow that the yes stands over the no in any letters. In one row it lies as low as the bar at the foot, under
  // which nobody presses the button that opens.
  test.use({ viewport: { width: 320, height: 690 }, hasTouch: true });

  /** The place of the button that asks, with its yes under it once it was pressed. */
  const above = async (page: Page) => {
    await visit(page, "parts");
    await remove(page).click();
    await expect(yes(page)).toBeEnabled();
    return lay(page, remove(page), yes(page), async () => {
      await page.keyboard.press("Escape");
      await expect(page.getByRole("alertdialog")).toBeHidden();
    });
  };
  const presses = {
    "a double click": (page: Page, x: number, y: number) =>
      page.mouse.dblclick(x, y, { delay: 40 }),
    "two taps": async (page: Page, x: number, y: number) => {
      await page.touchscreen.tap(x, y);
      await page.waitForTimeout(180);
      await page.touchscreen.tap(x, y);
    },
    "a press that is held, and let go once the yes takes one": async (
      page: Page,
      x: number,
      y: number,
    ) => {
      await page.mouse.click(x, y);
      // Until it is there to be pressed: before that the press would be one outside, which closes it.
      await yes(page).hover();
      await page.mouse.down();
      await expect(yes(page)).toBeEnabled();
      await page.mouse.up();
    },
  };
  for (const [what, press] of Object.entries(presses)) {
    test(`${what}: the question opens and is not answered`, async ({ page }) => {
      const [x, y] = await above(page);
      await press(page, x, y);
      await expect(yes(page)).toBeEnabled();
      await expect(page.getByText("Removing…")).toBeHidden();
      // Whoever has read it presses once.
      await page.mouse.click(x, y);
      await expect(page.getByText("Removing…")).toBeVisible();
    });
  }
});

test("a key that is held opens the question and does not answer it", async ({ page }) => {
  await visit(page, "parts");
  await remove(page).focus();
  for (let times = 0; times < 5; times++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  // Nor when it is held on the yes before that takes a press.
  await yes(page).focus();
  for (let times = 0; times < 12; times++) {
    await page.keyboard.down("Enter");
    await page.waitForTimeout(60);
  }
  await page.keyboard.up("Enter");
  await expect(yes(page)).toBeEnabled();
  await expect(page.getByText("Removing…")).toBeHidden();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Removing…")).toBeVisible();
});

test("a secret is not gone by the second press of what made it", async ({ page }) => {
  await visit(page, "parts");
  const form = page.getByRole("form", { name: "A key for an agent" });
  await form.getByLabel("What the key is for").fill("ops");
  await form.getByRole("button", { name: "Make the key" }).click();
  const made = page.getByRole("region", { name: "It was added" });
  const saved = made.getByRole("button", { name: "I have saved it" });
  // As a second press would, wherever it lies.
  await saved.waitFor();
  const there = await saved.boundingBox();
  await page.mouse.click((there?.x ?? 0) + 20, (there?.y ?? 0) + 10);
  await expect(saved).toBeEnabled();
  await expect(page.getByText("example-key-for-ops")).toBeVisible();
  await saved.click();
  await expect(page.getByText("example-key-for-ops")).toBeHidden();
});

test("a secret that came up out of sight can be said to be saved without a look at it", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 300 });
  await visit(page, "parts");
  const secret = page.locator("#secret");
  await expect(secret).not.toBeInViewport();
  const saved = secret.getByRole("button", { name: "I have saved it" });
  await expect(saved).toBeEnabled();
  // As a screen reader presses it.
  await saved.evaluate((one: HTMLElement) => one.click());
  await expect(secret).toContainText("will not be shown again");
});
