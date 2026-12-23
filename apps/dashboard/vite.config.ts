import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";
import { mockApi } from "./mock/plugin.ts";

// `--mode mock` serves the in-memory API from ./mock. It is a dev/preview middleware only, so none of
// it can end up in the production bundle.
export default defineConfig(({ mode }) => {
  const backend = process.env.MONITORLY_DEV_SERVER ?? "http://127.0.0.1:8080";
  const proxy = Object.fromEntries(
    ["/api", "/assets/ast_", "/status/"].map((path) => [path, { target: backend, ws: true }]),
  );
  return {
    plugins: [svelte(), ...(mode === "mock" ? [mockApi()] : [])],
    server: { port: 5173, proxy: mode === "mock" ? undefined : proxy },
    build: {
      target: "es2022",
      // The content security policy has no `data:` for fonts, and inlined assets would be blocked.
      assetsInlineLimit: 0,
      // User uploads are served from /assets, so the bundle lives elsewhere.
      assetsDir: "app",
      // dist/.gitkeep lets the server crate compile before the dashboard is built.
      emptyOutDir: true,
    },
    resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
    test: {
      environment: "jsdom",
      include: ["src/**/*.test.ts"],
      setupFiles: ["src/test-setup.ts"],
    },
  };
});
