import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { editorMock } from "./mock.ts";

const dashboard = fileURLToPath(new URL("..", import.meta.url));

/** The editor on its own, with an in-memory API and the real renderer: `pnpm exec vite -c e2e-editor/vite.config.ts`. */
export default defineConfig({
  root: fileURLToPath(new URL("harness", import.meta.url)),
  cacheDir: `${dashboard}/node_modules/.vite-editor`,
  plugins: [svelte({ configFile: `${dashboard}/svelte.config.js` }), editorMock()],
  server: { port: 5188, strictPort: true, fs: { allow: [dashboard] } },
});
