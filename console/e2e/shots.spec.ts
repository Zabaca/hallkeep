// Pictures of the kit, kept in shots/ to compare a change against. `bun run shots`.
import { test, themes, views, visit, widths } from "./kit.ts";

test.skip(process.env["SHOTS"] === undefined, "run with `bun run shots`");

const out = (name: string, width: number, theme: string) => `shots/${name}-${width}-${theme}.png`;

for (const width of widths) {
  for (const theme of themes) {
    test.describe(`${width} ${theme}`, () => {
      test.use({ viewport: { width, height: width === 360 ? 740 : 900 } });

      for (const view of views) {
        const name = view.replace("&open=", "-");
        test(name, async ({ page }) => {
          await visit(page, view, theme);
          if (view === "parts") {
            // One picture for each part: the whole page is too long to look at. The bar would
            // lie over whatever is scrolled under it.
            await page.addStyleTag({ content: ".bar, .bar-find { position: static }" });
            for (const part of await page.locator(".part").all()) {
              const id = await part.getAttribute("id");
              await part.screenshot({
                path: out(`part-${id}`, width, theme),
                animations: "disabled",
              });
            }
            return;
          }
          // As tall as the page, so that what is fixed to the bottom is drawn at the bottom.
          const tall = await page.evaluate(() => document.documentElement.scrollHeight);
          await page.setViewportSize({ width, height: Math.max(tall, width === 360 ? 740 : 900) });
          await page.screenshot({ path: out(name, width, theme), animations: "disabled" });
        });
      }

      test("the line, a menu, a dialog and a tooltip", async ({ page }) => {
        await visit(page, "home", theme);
        const line = page.getByRole("combobox");
        await line.click();
        await line.fill("give priya grafana");
        await page.getByRole("listbox").waitFor();
        await page.screenshot({ path: out("line", width, theme), animations: "disabled" });

        await visit(page, "people", theme);
        await page.getByRole("button", { name: "More" }).click();
        await page.getByRole("menu").waitFor();
        await page.screenshot({ path: out("more", width, theme), animations: "disabled" });

        await visit(page, "parts", theme);
        await page.getByRole("button", { name: "Remove Notion" }).click();
        await page.getByRole("alertdialog").waitFor();
        await page.screenshot({ path: out("confirm", width, theme), animations: "disabled" });
      });
    });
  }
}
