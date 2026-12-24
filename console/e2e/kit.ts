// What every browser test does first.
import { test as base, expect, type Page } from "@playwright/test";

export const widths = [360, 1440] as const;
export const themes = ["light", "dark"] as const;
export const views = [
  "parts",
  "home",
  "apps",
  "apps&open=grafana",
  "people",
  "keys&open=new-key",
  "not-found",
  "not-allowed",
  "offline",
] as const;

/** A test that also fails when the page logs an error or a warning, or throws. */
export const test = base.extend<{ quiet: undefined }>({
  quiet: [
    async ({ page }, use) => {
      const said: string[] = [];
      page.on("pageerror", (error) => said.push(error.message));
      page.on("console", (message) => {
        if (message.type() === "error" || message.type() === "warning") said.push(message.text());
      });
      await use(undefined);
      expect(said, "the page logged errors or warnings").toEqual([]);
    },
    { auto: true },
  ],
});

/** Opens a view of the page of parts and waits for its faces, so that pictures compare. */
export const visit = async (page: Page, view: string, theme = "light") => {
  await page.goto(`/kit?view=${view}&theme=${theme}`);
  await page.locator("main").waitFor();
  await page.evaluate(() => document.fonts.ready);
};

export { expect };
