import { defineConfig, devices } from "@playwright/test";

const ci = process.env["CI"] !== undefined;
// One for each checkout: with one for all, a run takes the server of another checkout, tests that one's pages, and loses
// them when it ends.
const port =
  5200 + [...import.meta.dirname].reduce((sum, one) => (sum * 31 + one.charCodeAt(0)) % 700, 0);

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: ci,
  retries: 0,
  reporter: ci ? [["list"], ["github"]] : "list",
  use: {
    ...devices["Desktop Chrome"],
    baseURL: `http://localhost:${port}`,
    timezoneId: "Europe/Berlin",
    locale: "en-GB",
    viewport: { width: 1440, height: 900 },
  },
  // The page of parts exists only in the development server.
  webServer: {
    command: `bunx vite --port ${port} --strictPort`,
    url: `http://localhost:${port}/kit`,
    reuseExistingServer: false,
  },
});
