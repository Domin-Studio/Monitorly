import { expect, it } from "vitest";
import { channelConfig, channelDefaults, channelProblems, fieldHelp } from "./channels";
import type { ChannelField, ChannelKind } from "./types";

const field = (
  name: string,
  type: ChannelField["type"],
  extra: Partial<ChannelField> = {},
): ChannelField => ({
  name,
  label: name,
  type,
  required: true,
  sensitive: false,
  help: "",
  ...extra,
});
const kind: ChannelKind = {
  kind: "x",
  name: "X",
  fields: [
    field("to", "list"),
    field("topic", "text"),
    field("silent", "bool", { required: false }),
    field("priority", "number", { required: false }),
    field("server", "text", { default: "https://ntfy.sh" }),
  ],
};

it("starts with the server's defaults", () => {
  expect(channelDefaults(kind)).toEqual({
    to: [],
    topic: "",
    silent: false,
    priority: "",
    server: "https://ntfy.sh",
  });
});

it("requires text and entries, not just presence", () => {
  expect(Object.keys(channelProblems(kind, { ...channelDefaults(kind), topic: "  " }))).toEqual([
    "to",
    "topic",
  ]);
  expect(channelProblems(kind, { to: ["a@b.example"], topic: "t", server: "s" })).toEqual({});
});

it("sends numbers as numbers and leaves empty ones out", () => {
  expect(channelConfig(kind, { topic: "t", priority: "4" })).toEqual({ topic: "t", priority: 4 });
  expect(channelConfig(kind, { topic: "t", priority: "" })).toEqual({ topic: "t" });
});

it("does not repeat that a field is optional", () => {
  expect(fieldHelp(field("a", "text", { help: "Optional. A role ID." }))).toBe("A role ID.");
  expect(fieldHelp(field("a", "text"))).toBeUndefined();
});
