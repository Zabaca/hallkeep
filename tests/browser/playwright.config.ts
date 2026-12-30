import { defineConfig, devices } from "@playwright/test";

const ci = process.env.CI !== undefined;
// With the image and programs that others wrote: scripts/test-containers. Grafana is slow to draw its
// first page.
const containers = process.env.CONTAINERS !== undefined;

export default defineConfig({
  testDir: ".",
  // The journeys have a config of their own, for three browsers: journeys.config.ts. So does the
  // library of packages/js: library.config.ts. apps/ is run one app at a time by scripts/try-app,
  // which names the app, saml/ by scripts/test-saml-apps, and saml-servers/ by scripts/test-saml-servers.
  testIgnore: containers
    ? ["journeys/**", "library/**", "saml-servers/**", ...(process.env.APP ? [] : ["apps/**", "saml/**"])]
    : [
        "journeys/**",
        "library/**",
        "apps/**",
        "saml/**",
        "saml-servers/**",
        "grafana.spec.ts",
        "front-check.spec.ts",
        "console-apps-grafana.spec.ts",
      ],
  // The machines of CI differ by nearly twice in how fast they are.
  timeout: containers ? 8 * 60_000 : ci ? 60_000 : 30_000,
  expect: { timeout: containers ? 20_000 : 5_000 },
  fullyParallel: true,
  // Of the four cores of CI's machine. The default is two, which takes 18 percent longer; four saves
  // another 7, but leaves nothing free for what a test waits for.
  workers: ci ? 3 : undefined,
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
