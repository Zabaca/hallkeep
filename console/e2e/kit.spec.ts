// What must hold on every view, at both widths, in both themes: WCAG AA as axe reads it, and
// nothing that scrolls sideways. And what moves stands still for who asks.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test, themes, views, visit, widths } from "./kit.ts";

const rules = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];

const check = async (page: Page, what: string, except: string[] = []) => {
  // Something that is still fading in has less contrast than it will have.
  await page.evaluate(async () => {
    const ending = document
      .getAnimations()
      .filter((one) => one.effect?.getComputedTiming().endTime !== Number.POSITIVE_INFINITY);
    await Promise.allSettled(ending.map((one) => one.finished));
  });
  const { violations } = await new AxeBuilder({ page })
    .withTags(rules)
    .disableRules(except)
    .analyze();
  const short = violations.map((v) => ({
    rule: v.id,
    help: v.help,
    at: v.nodes.slice(0, 4).map((n) => `${n.target.join(" ")} :: ${n.failureSummary}`),
  }));
  expect(short, what).toEqual([]);
  const { wide, has } = await page.evaluate(() => ({
    wide: document.documentElement.scrollWidth,
    has: window.innerWidth,
  }));
  expect(wide, `${what} scrolls sideways`).toBeLessThanOrEqual(has);
};

/** Each thing that only shows when asked for, and how to ask. */
const overlays: Record<
  string,
  { view: string; except?: string[]; open: (page: Page) => Promise<void> }
> = {
  // React Aria hides the rest of the page while a combobox's list is open. The focus stays in
  // the box, and Tab closes the list and unhides (keyboard.spec.ts), so nothing hidden is reached.
  "the line's results": {
    view: "home",
    except: ["aria-hidden-focus"],
    open: async (page) => {
      await page.getByRole("combobox").fill("give priya grafana");
      await page.getByRole("option", { name: /Give Priya/ }).waitFor();
      await page.getByRole("combobox").press("ArrowDown");
    },
  },
  "the line with nothing": {
    view: "home",
    except: ["aria-hidden-focus"],
    open: async (page) => {
      await page.getByRole("combobox").fill("zzzz");
      await page.getByText("Nothing here is called that").waitFor();
    },
  },
  "the More menu": {
    view: "people",
    open: async (page) => {
      await page.getByRole("button", { name: "More" }).focus();
      await page.keyboard.press("Enter");
      await page.getByRole("menu").waitFor();
    },
  },
  "a confirmation": {
    view: "parts",
    open: async (page) => {
      await page.getByRole("button", { name: "Remove Notion" }).click();
      await page.getByRole("alertdialog").waitFor();
    },
  },
  "copy as, on the accent": {
    view: "home",
    open: async (page) => {
      await page.getByRole("button", { name: "Copy as…" }).first().click();
      await page.getByRole("dialog", { name: "Copy as" }).waitFor();
    },
  },
  "a time's exact one": {
    view: "parts",
    open: async (page) => {
      await page.locator("#times time").first().focus();
      await expect(page.locator("#times [role=tooltip]").first()).toBeVisible();
    },
  },
  "everything folded, opened": {
    view: "parts",
    open: async (page) => {
      const closed = page.locator("details:not([open]) > summary:visible");
      while ((await closed.count()) > 0) await closed.first().click();
    },
  },
  "a form's error at its field": {
    view: "parts",
    open: async (page) => {
      await page.getByRole("button", { name: "Add Grafana for 18 people" }).click();
      await page.getByText("This address is not https").waitFor();
    },
  },
  "failures and answers": {
    view: "parts",
    open: async (page) => {
      await page.getByRole("button", { name: "Add Riverside Lab" }).click();
      await page.getByRole("button", { name: "Yes, make Tom an admin" }).first().click();
      await page.locator("#requests [data-answered]").first().waitFor();
      await expect(page.locator("#buttons .problem")).toBeVisible();
    },
  },
};

for (const width of widths) {
  for (const theme of themes) {
    test.describe(`${width} px, ${theme}`, () => {
      test.use({ viewport: { width, height: width === 360 ? 740 : 900 } });

      for (const view of views) {
        test(`${view}: WCAG AA and no sideways scroll`, async ({ page }) => {
          await visit(page, view, theme);
          await check(page, view);
        });
      }

      for (const [name, overlay] of Object.entries(overlays)) {
        test(`${name}: WCAG AA and no sideways scroll`, async ({ page }) => {
          // Contrast is read off the screen, so nothing may still be fading in.
          await page.emulateMedia({ reducedMotion: "reduce" });
          await visit(page, overlay.view, theme);
          await overlay.open(page);
          await check(page, name, overlay.except);
        });
      }
    });
  }
}

const moving = (page: Page) =>
  page.evaluate(() =>
    document
      .getAnimations()
      .filter((a) => a.playState === "running")
      .map((a) => (a as CSSAnimation).animationName ?? "transition"),
  );

test.describe("motion", () => {
  test("there is some for who has not asked for less", async ({ page }) => {
    await visit(page, "parts");
    expect(await moving(page)).toEqual(expect.arrayContaining(["breathe", "spin"]));
  });

  test("none for who has: loading, waiting, opening", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await visit(page, "parts");
    expect(await moving(page)).toEqual([]);
    await page.getByRole("button", { name: "Remove Notion" }).click();
    await page.getByRole("alertdialog").waitFor();
    expect(await moving(page)).toEqual([]);
    await visit(page, "apps");
    await page.getByRole("button", { name: /Grafana/ }).click();
    await page.getByRole("heading", { name: "Grafana", exact: true }).waitFor();
    expect(await moving(page)).toEqual([]);
    await page.getByRole("button", { name: "More" }).click();
    await page.getByRole("menu").waitFor();
    expect(await moving(page)).toEqual([]);
  });
});
