import { defineConfig } from "@playwright/test";

/** Tests the production build against the in-memory API of ./mock, with the server's security policy. */
export default defineConfig({
  testDir: ".",
  outputDir: "../test-results/dashboard",
  fullyParallel: true,
  workers: 4,
  retries: 0,
  reporter: "list",
  use: {
    baseURL: "http://localhost:5190",
    viewport: { width: 1440, height: 900 },
    locale: "en-GB",
    timezoneId: "Europe/Berlin",
    trace: "retain-on-failure",
    // For machines whose installed browser is not the one this Playwright version expects.
    launchOptions: {
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_PATH ?? process.env.PLAYWRIGHT_CHROMIUM,
    },
  },
  webServer: {
    command: "pnpm exec vite build && pnpm exec vite preview --mode mock --port 5190 --strictPort",
    cwd: "..",
    url: "http://localhost:5190",
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});
