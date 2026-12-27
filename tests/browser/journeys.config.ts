// The journeys, each as a person goes through it, in the three browsers that people have. The rest of
// the suite stays in one, to keep its time: `scripts/test-browser -c journeys.config.ts` runs these.

import { defineConfig, devices } from "@playwright/test";
import base from "./playwright.config.ts";

export default defineConfig({
  ...base,
  testDir: "./journeys",
  testIgnore: undefined,
  timeout: 90_000,
  // Three browsers at once: a page can be slow to come.
  expect: { timeout: 15_000 },
  // Much of a journey is waiting for a page, so there are more at once than by default.
  workers: process.env.CI === undefined ? undefined : 4,
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "firefox", use: { ...devices["Desktop Firefox"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"], deviceScaleFactor: 1 } },
    // By keyboard alone, with what is said written to said/.
    { name: "keyboard", use: { ...devices["Desktop Chrome"] }, grep: /in light/ },
  ],
});
