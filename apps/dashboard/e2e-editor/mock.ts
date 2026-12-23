import { spawn, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";
import { demoLayout, groups, monitors, pageData, providers } from "./fixtures.ts";

/** In-memory status page API. Pages are independent, so tests that use their own page can run in parallel. */

type Json = Record<string, unknown>;

class Renderer {
  #process: ChildProcess | undefined;
  #waiting: ((reply: Json) => void)[] = [];

  #start(): ChildProcess {
    if (this.#process && this.#process.exitCode === null) return this.#process;
    const exe = process.platform === "win32" ? ".exe" : "";
    const target = process.env.CARGO_TARGET_DIR ?? fileURLToPath(new URL("bridge/target", import.meta.url));
    const path = `${target}/debug/editor-render-bridge${exe}`;
    if (!existsSync(path))
      throw new Error(`${path} is missing. Run: cargo build --manifest-path e2e-editor/bridge/Cargo.toml`);
    const child = spawn(path, { stdio: ["pipe", "pipe", "inherit"] });
    createInterface({ input: child.stdout! }).on("line", (line) => this.#waiting.shift()?.(JSON.parse(line)));
    process.on("exit", () => child.kill());
    return (this.#process = child);
  }
  ask(request: Json): Promise<Json> {
    const child = this.#start();
    return new Promise((resolve) => {
      this.#waiting.push(resolve);
      child.stdin!.write(`${JSON.stringify(request)}\n`);
    });
  }
}

interface Version {
  version: number;
  note: string;
  author: string;
  created_at: number;
  layout: unknown;
}
interface Page {
  id: string;
  draft: unknown;
  draft_updated_at: number;
  versions: Version[];
  /** Previews requested so far, for assertions about traffic. */
  previews: number;
}

const themes: Json[] = [];
const assets: (Json & { body: Buffer })[] = [];
const pages = new Map<string, Page>();
let clock = Date.now();
const now = () => (clock = Math.max(clock + 1, Date.now()));

function page(id: string): Page {
  let found = pages.get(id);
  if (!found) {
    const draft = id.startsWith("empty") ? { version: 1, sections: [] } : demoLayout();
    const versions: Version[] =
      id.startsWith("empty") || id.startsWith("new")
        ? []
        : [
            {
              version: 1,
              note: "First version",
              author: "Robin Vale",
              created_at: Date.now() - 6 * 86_400_000,
              layout: draft,
            },
          ];
    found = { id, draft, draft_updated_at: now(), versions, previews: 0 };
    pages.set(id, found);
  }
  return found;
}

function view(p: Page): Json {
  const last = p.versions.at(-1);
  return {
    id: p.id,
    name: "Acme status",
    slug: "acme",
    custom_domain: null,
    domain_verified: false,
    domain_token: "",
    access: "public",
    indexable: true,
    draft: p.draft,
    draft_updated_at: p.draft_updated_at,
    published_version: last?.version ?? null,
    published_at: last?.created_at ?? null,
    has_unpublished_changes: JSON.stringify(last?.layout) !== JSON.stringify(p.draft),
    subscriber_count: 12,
    created_at: 0,
  };
}

const read = async (req: IncomingMessage): Promise<Buffer> => {
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk as Buffer);
  return Buffer.concat(chunks);
};

export function editorMock(): Plugin {
  const renderer = new Renderer();

  async function handle(req: IncomingMessage, res: ServerResponse, next: () => void) {
    const url = new URL(req.url ?? "/", "http://localhost");
    const json = (value: unknown, status = 200) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(value));
    };
    const fail = (status: number, code: string, message: string) =>
      json({ error: { code, message } }, status);
    const list = (data: unknown[]) => json({ data, next_cursor: null });

    const asset = /^\/assets\/(ast_\w+)$/.exec(url.pathname);
    if (asset) {
      const found = assets.find((a) => a.id === asset[1]);
      if (!found) return fail(404, "not_found", "Not found");
      res.writeHead(200, { "content-type": String(found.content_type) });
      return res.end(found.body);
    }
    const route = /^\/api\/v1\/orgs\/org_1\/(.*)$/.exec(url.pathname)?.[1];
    if (!route) return next();
    if (req.method !== "GET" && req.headers["x-monitorly-csrf"] !== "1")
      return fail(403, "forbidden", "CSRF header is missing");

    if (route === "monitors") return list(monitors);
    if (route === "groups") return list(groups);
    if (route === "providers") return list(providers);
    if (route === "themes" && req.method === "GET") return list(themes);
    if (route === "themes") {
      const body = JSON.parse((await read(req)).toString()) as Json;
      const now = Date.now();
      themes.push({ id: `thm_${themes.length + 1}`, created_at: now, updated_at: now, ...body });
      return json(themes.at(-1), 201);
    }
    if (route === "assets" && req.method === "GET") return list(assets.map(({ body: _, ...a }) => a));
    if (route === "assets") {
      const form = await new Response(new Uint8Array(await read(req)), {
        headers: { "content-type": req.headers["content-type"]! },
      }).formData();
      const file = form.get("file") as File;
      const id = `ast_${assets.length + 1}`;
      const meta = {
        id,
        name: file.name,
        content_type: file.type,
        size: file.size,
        url: `/assets/${id}`,
        created_at: now(),
      };
      assets.unshift({ ...meta, body: Buffer.from(await file.arrayBuffer()) });
      return json(meta, 201);
    }

    const [, id, action = "", n, sub] =
      /^status-pages\/(\w+)(?:\/(\w+))?(?:\/(\d+))?(?:\/(\w+))?$/.exec(route) ?? [];
    if (!id) return fail(404, "not_found", "Not found");
    const p = page(id);
    const body = req.method === "GET" ? {} : (JSON.parse((await read(req)).toString() || "{}") as Json);
    if (!action) return json(view(p));
    if (action === "preview") {
      p.previews++;
      const reply = await renderer.ask({
        layout: body.layout,
        data: pageData(),
        public: body.public === true,
      });
      if (reply.error) return fail(422, "validation_failed", String(reply.error));
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      return res.end(reply.html);
    }
    if (action === "draft") {
      if (body.base_updated_at !== p.draft_updated_at)
        return fail(409, "conflict", "Someone else saved this page.");
      const reply = await renderer.ask({ store: true, layout: body.layout });
      if (reply.error) return fail(422, "validation_failed", String(reply.error));
      p.draft = reply.layout;
      p.draft_updated_at = now();
      return json({ draft_updated_at: p.draft_updated_at });
    }
    if (action === "publish") {
      const version = {
        version: (p.versions.at(-1)?.version ?? 0) + 1,
        note: String(body.note ?? ""),
        author: "Sam Okafor",
        created_at: now(),
        layout: p.draft,
      };
      p.versions.push(version);
      return json(version);
    }
    if (action === "versions" && !n) return list([...p.versions].reverse().map(({ layout: _, ...v }) => v));
    const version = p.versions.find((v) => v.version === Number(n));
    if (!version) return fail(404, "not_found", "Not found");
    if (sub === "restore") {
      p.draft = version.layout;
      p.draft_updated_at = now();
      return json(view(p));
    }
    return json(version);
  }

  return {
    name: "editor-mock",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        handle(req, res, next).catch((error: Error) => {
          res.writeHead(500, { "content-type": "application/json" });
          res.end(JSON.stringify({ error: { code: "internal", message: error.message } }));
        });
      });
    },
  };
}
