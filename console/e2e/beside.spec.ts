// The list with the thing beside it: closing returns to the row it came from.
import { expect, test, visit, widths } from "./kit.ts";

for (const width of widths) {
  test.describe(`${width} px`, () => {
    // Short, so that the list has somewhere to be scrolled to.
    test.use({ viewport: { width, height: 420 } });

    for (const [view, name] of [
      ["apps", "Payroll"],
      ["people", "Sade Bello"],
    ] as const) {
      test(`${view}: Escape and the browser's back return to the same row`, async ({ page }) => {
        await visit(page, view);
        const row = page.locator("main button[data-thing]", { hasText: name });
        const thing = page.getByRole("region", { name });
        await row.focus();
        await row.scrollIntoViewIfNeeded();
        const scrolled = await page.evaluate(() => window.scrollY);
        expect(scrolled).toBeGreaterThan(0);

        await page.keyboard.press("Enter");
        await expect(thing).toBeFocused();
        expect(page.url()).toContain("open=");
        if (width === 360) await expect(row).toBeHidden();
        else await expect(row).toHaveAttribute("aria-current", "true");

        await page.keyboard.press("Escape");
        await expect(thing).toBeHidden();
        await expect(row).toBeFocused();
        expect(page.url()).not.toContain("open=");
        await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(scrolled);

        await page.keyboard.press("Enter");
        await expect(thing).toBeFocused();
        await page.goBack();
        await expect(thing).toBeHidden();
        await expect(row).toBeFocused();
        await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(scrolled);
      });
    }
  });
}

test("narrow: the way back is a button, and it returns to the row", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await visit(page, "apps");
  const row = page.locator("main button[data-thing]", { hasText: "Grafana" });
  await row.click();
  await page.getByRole("button", { name: "Back to Apps" }).click();
  await expect(row).toBeFocused();
});

test("from a link to an open thing, Escape shows the list without leaving", async ({ page }) => {
  await visit(page, "apps&open=grafana");
  await expect(page.getByRole("region", { name: "Grafana" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("region", { name: "Grafana" })).toBeHidden();
  expect(page.url()).toContain("view=apps");
  expect(page.url()).not.toContain("open=");
});

test("choosing another while one is open: back goes to the list", async ({ page }) => {
  await visit(page, "apps");
  await page.locator("main button[data-thing]", { hasText: "Figma" }).click();
  await page.locator("main button[data-thing]", { hasText: "Notion" }).click();
  await expect(page.getByRole("region", { name: "Notion" })).toBeVisible();
  await page.goBack();
  await expect(page.locator(".leaf-thing")).toBeHidden();
  expect(page.url()).toContain("view=apps");
});

test("Escape that belongs to a menu, a dialog or a field leaves the thing open", async ({
  page,
}) => {
  await visit(page, "apps&open=grafana");
  const thing = page.getByRole("region", { name: "Grafana" });

  await page.getByRole("button", { name: "More" }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toBeHidden();
  await expect(thing).toBeVisible();

  await thing.locator("summary", { hasText: "Advanced" }).click();
  await page.getByRole("button", { name: "Remove Grafana" }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toBeHidden();
  await expect(thing).toBeVisible();

  await page.getByRole("combobox").click();
  await page.keyboard.press("Escape");
  await expect(thing).toBeVisible();
});

test("Escape twice before the page has moved goes back once", async ({ page }) => {
  await visit(page, "people");
  await visit(page, "apps");
  await page.locator("main button[data-thing]", { hasText: "Figma" }).click();
  await expect(page.getByRole("region", { name: "Figma" })).toBeFocused();
  await page.evaluate(() => {
    for (let i = 0; i < 2; i += 1) {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    }
  });
  await expect(page.getByRole("region", { name: "Figma" })).toBeHidden();
  // A second step back would have landed on the page visited before.
  await page.waitForTimeout(300);
  expect(page.url()).toContain("view=apps");
});

test("going offline is said on the page, and unsaid", async ({ page, context }) => {
  await visit(page, "home");
  await context.setOffline(true);
  await expect(page.getByText("You are offline.")).toBeVisible();
  await context.setOffline(false);
  await expect(page.getByText("You are offline.")).toBeHidden();
});
