import type { Connect, Plugin, PreviewServer, ViteDevServer } from "vite";
import { handle, upgrade } from "./server.ts";

/** The policy the Rust server sends, so that violations show up in the end-to-end tests. */
const CSP =
  "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; font-src 'self'; frame-src 'self' blob:";

export function mockApi(): Plugin {
  const install = (server: ViteDevServer | PreviewServer, csp: boolean) => {
    const middleware: Connect.NextHandleFunction = (request, response, next) => {
      if (csp) response.setHeader("content-security-policy", CSP);
      handle(request, response).then((done) => done || next(), next);
    };
    server.middlewares.use(middleware);
    server.httpServer?.on("upgrade", upgrade);
  };
  return {
    name: "monitorly-mock-api",
    apply: () => true,
    configureServer: (server) => install(server, false),
    configurePreviewServer: (server) => install(server, true),
  };
}
