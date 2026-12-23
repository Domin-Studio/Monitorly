import type { Component } from "svelte";

export type Params = Record<string, string>;
export interface Route {
  path: string;
  /** Loaded on demand; every page is its own chunk. */
  load: () => Promise<{ default: Component<any> }>;
  /** Pages without the application shell. `public` ones need no session. */
  layout?: "app" | "public" | "bare";
  title?: string;
  /** Navigation entry to highlight; defaults to the first path segment. */
  section?: string;
}

export function compile(path: string): (pathname: string) => Params | null {
  const names: string[] = [];
  const source = path
    .split("/")
    .map((part) => {
      if (!part.startsWith(":")) return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      names.push(part.slice(1));
      return "([^/]+)";
    })
    .join("/");
  const pattern = new RegExp(`^${source}/?$`);
  return (pathname) => {
    const match = pattern.exec(pathname);
    if (!match) return null;
    try {
      return Object.fromEntries(names.map((name, i) => [name, decodeURIComponent(match[i + 1])]));
    } catch {
      return null;
    }
  };
}

export function createMatcher(routes: readonly Route[]) {
  const compiled = routes.map((route) => ({ route, test: compile(route.path) }));
  return (pathname: string): { route: Route; params: Params } | null => {
    for (const { route, test } of compiled) {
      const params = test(pathname);
      if (params) return { route, params };
    }
    return null;
  };
}

/** Paths answered by the server itself rather than by this application. */
const SERVER_PATHS = /^\/(api|assets|status|healthz|readyz|metrics)(\/|$)/;

/** Decides whether a click on a link should be handled in the page. */
export function isInternalClick(
  event: MouseEvent,
  link: HTMLAnchorElement,
  origin = location.origin,
): boolean {
  return (
    event.button === 0 &&
    !event.defaultPrevented &&
    !(event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) &&
    (!link.target || link.target === "_self") &&
    !link.hasAttribute("download") &&
    link.origin === origin &&
    !SERVER_PATHS.test(link.pathname)
  );
}

/** Only same-origin paths are accepted, so `?next=` cannot be used to leave the site. */
export function safeNext(next: string | null): string {
  return next && /^\/(?![/\\])/.test(next) ? next : "/";
}
