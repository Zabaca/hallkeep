import { defineConfig, devices } from "@playwright/test";

const ci = process.env.CI !== undefined;
// With the image and programs that others wrote: scripts/test-containers. Grafana is slow to draw its
// first page.
const containers = process.env.CONTAINERS !== undefined;

export default defineConfig({
  testDir: ".",
  // The journeys have a config of their own, for three browsers: journeys.config.ts. apps/ is run one
  // app at a time by scripts/try-app, which names the app.
  testIgnore: containers
    ? ["journeys/**", ...(process.env.APP ? [] : ["apps/**"])]
    : [
        "journeys/**",
        "apps/**",
        "grafana.spec.ts",
        "front-check.spec.ts",
        "console-apps-grafana.spec.ts",
      ],
  timeout: containers ? 8 * 60_000 : 30_000,
  expect: { timeout: containers ? 20_000 : 5_000 },
  fullyParallel: true,
  forbidOnly: ci,
  retries: 0,
  reporter: ci ? [["list"], ["github"]] : "list",
  use: {
    ...devices["Desktop Chrome"],
    viewport: { width: 1440, height: 900 },
    // What the page showed and asked for, step by step.
    trace: ci ? "retain-on-failure" : "off",
  },
});
