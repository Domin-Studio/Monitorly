import { describe, expect, it } from "vitest";
import { alphaOf, parseHex, withAlpha } from "../ui/color";
import { describeAssertion } from "./assertions";
import { describeAction } from "./audit";
import { cronParts } from "./cron";
import { score } from "./search";
import { slugify } from "./slug";
import { describeClient } from "./useragent";

it("makes addresses from names", () => {
  expect(slugify("Größe & Co.")).toBe("grosse-co");
  expect(slugify("  Café Ünal  ")).toBe("cafe-unal");
  expect(slugify("日本")).toBe("");
});

it("describes audit entries and leaves unknown ones readable", () => {
  expect(describeAction("monitor.created")).toBe("Created a monitor");
  expect(describeAction("automation.updated")).toBe("Changed an automation");
  expect(describeAction("member.role_changed")).toBe("Changed the role of a member");
  expect(describeAction("something.odd")).toBe("something.odd");
});

it("recognises browsers", () => {
  const chrome = "Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/140.0 Safari/537.36";
  expect(describeClient(chrome)).toBe("Chrome on Windows");
  expect(describeClient(`${chrome} Edg/140.0`)).toBe("Edge on Windows");
  expect(describeClient("curl/8.1")).toBe("curl/8.1");
  expect(describeClient("")).toBe("Unknown browser");
});

it("splits cron expressions", () => {
  expect(cronParts(" */5 0 * * MON-FRI ")).toEqual(["*/5", "0", "*", "*", "MON-FRI"]);
  expect(cronParts("* * * *")).toBeNull();
  expect(cronParts("$(rm) * * * *")).toBeNull();
});

it("reads assertions as a sentence", () => {
  expect(describeAssertion({ source: "json", path: "status", op: "equals", value: "ok" })).toBe(
    "JSON value status is ok",
  );
  expect(describeAssertion({ source: "header", path: "ETag", op: "exists", value: "x" })).toBe(
    "Header ETag exists",
  );
});

describe("search", () => {
  it("needs every word and prefers beginnings", () => {
    expect(score("API gateway", "gate api")).toBeGreaterThan(0);
    expect(score("API gateway", "api queue")).toBe(0);
    expect(score("API gateway", "api")).toBeGreaterThan(score("Public API", "api"));
    expect(score("Public API", "api")).toBeGreaterThan(score("Rapid", "api"));
  });
});

describe("colours", () => {
  it("normalises hex input", () => {
    expect(parseHex("#ABC")).toBe("#aabbcc");
    expect(parseHex("11223380")).toBe("#11223380");
    expect(parseHex("red")).toBeNull();
  });
  it("adds and removes transparency", () => {
    expect(withAlpha("#112233", 0.5)).toBe("#11223380");
    expect(withAlpha("#11223380", 1)).toBe("#112233");
    expect(alphaOf("#112233ff")).toBe(1);
  });
});
