// A company's own login server that others wrote, each in a container: scripts/test-saml-servers runs these.

import { defineConfig } from "@playwright/test";
import base from "./playwright.config.ts";

export default defineConfig({
  ...base,
  testDir: "./saml-servers",
  testIgnore: undefined,
  timeout: 4 * 60_000,
  expect: { timeout: 20_000 },
  workers: 1,
});
