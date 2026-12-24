import { defineConfig, devices } from "@playwright/test";

const ci = process.env.CI !== undefined;

export default defineConfig({
  testDir: ".",
  fullyParallel: true,
  forbidOnly: ci,
  retries: 0,
  reporter: ci ? [["list"], ["github"]] : "list",
  use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } },
});
