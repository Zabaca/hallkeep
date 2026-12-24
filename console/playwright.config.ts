import { defineConfig, devices } from "@playwright/test";

const port = 5199;
const ci = process.env["CI"] !== undefined;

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
    reuseExistingServer: !ci,
  },
});
