import { describe, expect, it } from "vitest";
import { routes } from "../routes";
import { compile, createMatcher, isInternalClick, safeNext } from "./router";

describe("matching", () => {
  it("decodes parameters and rejects broken escapes", () => {
    const test = compile("/plugins/:id");
    expect(test("/plugins/a%20b/")).toEqual({ id: "a b" });
    expect(test("/plugins/%E0%A4%A")).toBeNull();
    expect(test("/plugins/a/b")).toBeNull();
  });
  it("prefers fixed paths over parameters", () => {
    const match = createMatcher(routes);
    for (const path of ["/monitors/new", "/incidents/maintenance", "/plugins/marketplace"])
      expect(match(path)?.route.path).toBe(path);
    expect(match("/status-pages/stp_1/edit")?.route.layout).toBe("bare");
    expect(match("/nowhere")).toBeNull();
  });
});

describe("links", () => {
  const link = (href: string, attributes: Record<string, string> = {}) => {
    const a = document.createElement("a");
    a.href = href;
    for (const [k, v] of Object.entries(attributes)) a.setAttribute(k, v);
    return a;
  };
  const click = (init: MouseEventInit = {}) => new MouseEvent("click", { button: 0, ...init });
  it("handles plain clicks on own pages only", () => {
    expect(isInternalClick(click(), link("/monitors"))).toBe(true);
    expect(isInternalClick(click({ ctrlKey: true }), link("/monitors"))).toBe(false);
    expect(isInternalClick(click(), link("/monitors", { target: "_blank" }))).toBe(false);
    expect(isInternalClick(click(), link("https://other.example/monitors"))).toBe(false);
  });
  it("leaves server paths to the browser", () => {
    expect(isInternalClick(click(), link("/status/acme"))).toBe(false);
    expect(isInternalClick(click(), link("/api/v1/x"))).toBe(false);
    expect(isInternalClick(click(), link("/status-pages"))).toBe(true);
  });
  it("does not redirect to other sites after sign-in", () => {
    expect(safeNext("/monitors?tag=a")).toBe("/monitors?tag=a");
    for (const next of ["//evil.example", "/\\evil.example", "https://evil.example", "javascript:x", null])
      expect(safeNext(next)).toBe("/");
  });
});
