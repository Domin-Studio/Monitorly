import { defineConfig } from "@playwright/test";

/** One long journey through the real server, with the dashboard that is built into it. */
export default defineConfig({
  testDir: ".",
  outputDir: "../test-results/server",
  workers: 1,
  timeout: 120_000,
  expect: { timeout: 20_000 },
  reporter: "list",
  use: {
    viewport: { width: 1440, height: 900 },
    locale: "en-GB",
    trace: "retain-on-failure",
    actionTimeout: 15_000,
    launchOptions: {
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_PATH ?? process.env.PLAYWRIGHT_CHROMIUM,
    },
  },
});
