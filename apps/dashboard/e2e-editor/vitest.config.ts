import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

/** Runs the editor's unit tests on their own: `pnpm exec vitest run -c e2e-editor/vitest.config.ts`. */
export default defineConfig({
  root: new URL("..", import.meta.url).pathname.replace(/^\/([A-Z]:)/, "$1"),
  plugins: [svelte()],
  resolve: { conditions: ["browser"] },
  test: { environment: "jsdom", include: ["src/editor/**/*.test.ts"], setupFiles: ["src/test-setup.ts"] },
});
