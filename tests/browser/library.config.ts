// The library of packages/js against the real program, on each runtime that it is for:
// scripts/test-js runs these, after it built the library.

import { defineConfig } from "@playwright/test";
import base from "./playwright.config.ts";

export default defineConfig({
  ...base,
  testDir: "./library",
  testIgnore: undefined,
  timeout: 90_000,
  expect: { timeout: 15_000 },
  workers: 3,
});
