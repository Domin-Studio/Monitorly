import { describe, expect, it } from "vitest";
import {
  byUrgency,
  defaultHttp,
  defaultSpec,
  hostOf,
  KINDS,
  stripUserinfo,
  suggestName,
  target,
  validateSpec,
} from "./monitors";
import type { MonitorStatus, SpecOf } from "./types";

const http = (url: string): SpecOf<"http"> => ({ type: "http", ...defaultHttp(url) });

it("has a default for every type, which needs a target where one is required", () => {
  for (const { kind } of KINDS) {
    const spec = defaultSpec(kind);
    expect(spec.type).toBe(kind);
    const problems = Object.keys(validateSpec(spec));
    expect(problems.length > 0, kind).toBe(!["system", "heartbeat"].includes(kind));
  }
});

it("never shows credentials from a URL", () => {
  expect(stripUserinfo("https://user:pw@a.example/x")).toBe("https://a.example/x");
  expect(target(http("https://user:pw@a.example/x"))).toBe("a.example/x");
});

it("suggests a name and finds the host", () => {
  expect(suggestName(http("https://www.shop.example/cart"))).toBe("shop.example");
  expect(suggestName(http("http://10.0.0.5:8080/health"))).toBe("10.0.0.5");
  expect(suggestName(http("https:/"))).toBe("");
  expect(suggestName(defaultSpec("heartbeat"))).toBe("");
  expect(hostOf(http("https://api.example:8443/v1"))).toBe("api.example");
  expect(hostOf(http("not a url"))).toBe("");
});

it("lists problems first, then sorts by name", () => {
  const list = (["up:b", "paused:a", "down:z", "up:a", "degraded:c"] as const).map((x) => {
    const [status, name] = x.split(":");
    return { status: status as MonitorStatus, name };
  });
  expect(list.sort(byUrgency).map((m) => m.name)).toEqual(["z", "c", "a", "b", "a"]);
});

describe("validation", () => {
  it("wants a complete URL but accepts placeholders", () => {
    expect(validateSpec(http("example.com")).url).toContain("https:// or http://");
    expect(validateSpec(http("ftp://example.com")).url).toBeTruthy();
    expect(validateSpec(http("https://example.com"))).toEqual({});
    expect(validateSpec(http("{{secret:HOST}}/health"))).toEqual({});
  });
  it("points at the step with the problem", () => {
    const spec = defaultSpec("steps");
    spec.steps = [
      { name: "a", request: defaultHttp("https://a.example"), extract: [] },
      { name: "b", request: defaultHttp(), extract: [] },
    ];
    expect(Object.keys(validateSpec(spec))).toEqual(["steps.1.url"]);
  });
  it("checks ports and cron fields", () => {
    expect(validateSpec({ ...defaultSpec("tcp"), host: "a", port: 70000 })).toHaveProperty("port");
    expect(validateSpec({ ...defaultSpec("heartbeat"), cron: "0 2 * *" })).toHaveProperty("cron");
    expect(validateSpec({ ...defaultSpec("heartbeat"), cron: "0 2 * * *" })).toEqual({});
  });
});
