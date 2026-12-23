import { expect, it } from "vitest";
import { capabilities, newer } from "./plugins";

it.each([
  ["1.10.0", "1.9.2", true],
  ["1.0.0", "1.0.0", false],
  ["1.0.0", "1.0.0-beta.1", true],
  ["1.0.0-beta.1", "1.0.0", false],
  ["1.0.0-beta.10", "1.0.0-beta.2", true],
  ["2.0", "1.9.9", true],
])("%s newer than %s: %s", (a, b, result) => expect(newer(a, b)).toBe(result));

it("reads capabilities from any manifest", () => {
  expect(capabilities({})).toEqual([]);
  expect(capabilities({ capabilities: [{ type: "widget", id: "w", title: "Levels" }] })).toEqual([
    { type: "widget", id: "w", name: "Levels", config_schema: undefined },
  ]);
});
