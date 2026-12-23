import { defineConfig } from "@playwright/test";

/**
 * Editor tests against the real renderer. Build the bridge first:
 * `cargo build --manifest-path e2e-editor/bridge/Cargo.toml`, then
 * `pnpm exec playwright test -c e2e-editor`.
 */
export default defineConfig({
  testDir: "tests",
  outputDir: "../test-results/editor",
  fullyParallel: true,
  workers: 4,
  retries: 0,
  reporter: "list",
  use: {
    baseURL: "http://localhost:5188",
    viewport: { width: 1440, height: 900 },
    trace: "retain-on-failure",
    // For machines whose installed browser is not the one this Playwright version expects.
    launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM },
  },
  webServer: {
    command: "pnpm exec vite -c e2e-editor/vite.config.ts",
    cwd: "..",
    url: "http://localhost:5188",
    reuseExistingServer: true,
  },
});
