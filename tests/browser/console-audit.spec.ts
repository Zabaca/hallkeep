import type { Page } from "@playwright/test";
import { beside, held, northwind, pictures, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

/** With SHOTS=1, what is on the screen now at both widths, light and dark, held to the rules. */
async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1440, height: 900 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1440]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const height = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(height, width === 360 ? 780 : 900) });
      await held(page, name, `${width}-${colorScheme}`);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

test("who did that, and when: looked through, opened beside, and taken along", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home, groups } = await northwind(hallkeep, page);
  const rules = await page.request.get(
    `${hallkeep.address}/api/v1/organizations/northwind-dental/rules`,
  );
  await page.request.patch(`${hallkeep.address}/api/v1/organizations/northwind-dental/rules`, {
    headers: { origin: hallkeep.address, "if-match": rules.headers()["etag"] ?? "" },
    data: { longest_hours: 24 },
  });

  await page.goto(`${home}/audit-log`);
  await expect(title(page)).toHaveText("Audit log");
  await expect(page.locator(".log")).toContainText("You changed the sign-in rules: how long a sign-in counts");
  await shown(page, "walk-audit");

  await page.getByLabel("What happened", { exact: true }).selectOption("sign_in_rules_changed");
  await expect(page).toHaveURL(/what=sign_in_rules_changed/);
  await expect(page.getByRole("button", { name: /^Details of/ })).toHaveCount(1);
  await page.getByRole("button", { name: /^Details of/ }).click();
  await expect(beside(page)).toContainText("how long a sign-in counts");
  await expect(beside(page)).toContainText("7 days");
  await expect(beside(page)).toContainText("24 hours");
  await shown(page, "walk-entry");

  // What is looked for stands in the address, so it can be sent to someone and loaded again.
  await page.getByLabel("About whom or what").fill("front");
  await page.getByRole("button", { name: "Front desk" }).click();
  await expect(page).toHaveURL(new RegExp(`about=group.${groups.get("front-desk")}`));
  await expect(page.getByText("Nothing in the log matches")).toBeVisible();
  await page.getByLabel("What happened", { exact: true }).selectOption("");
  await page.reload();
  await expect(page.getByRole("button", { name: "Clear about whom or what" })).toBeVisible();
  await expect(page.getByRole("search")).toContainText("Front desk");
  await expect(page.locator(".log")).toContainText(/Ana Duarte.* in .*Front desk/);
  await shown(page, "walk-filtered");

  const link = page.getByRole("link", { name: "Download as a file" });
  await expect(link).toHaveAttribute("href", /export\?about=/);
  const file = await page.request.get(
    `${hallkeep.address}${await link.getAttribute("href")}`,
  );
  const lines = (await file.text()).trim().split("\n");
  expect(lines.length).toBeGreaterThan(2);
  expect(lines.every((line) => line.includes("front-desk") || line.includes("Front desk"))).toBe(
    true,
  );
});

pictures(async ({ look, groups }) => {
  await look("audit", "/audit-log");
  await look("audit-filtered", `/audit-log?about=group.${groups.get("front-desk")}`);
});
