import { expect, it } from "vitest";
import { defaultRule, describeScope, describeSteps, ruleCovers } from "./rules";
import type { NotificationRule, RuleConfig } from "./types";

const rule = (scope: RuleConfig["scope"]) => ({ config: { ...defaultRule(), scope } }) as NotificationRule;
const monitor = { id: "m1", group_id: "g1", tags: ["prod"] };

it("decides which monitors a rule covers", () => {
  expect(ruleCovers(rule({ kind: "everything" }), monitor)).toBe(true);
  expect(ruleCovers(rule({ kind: "monitors", values: ["m2"] }), monitor)).toBe(false);
  expect(ruleCovers(rule({ kind: "groups", values: ["g1"] }), monitor)).toBe(true);
  expect(ruleCovers(rule({ kind: "groups", values: ["g1"] }), { ...monitor, group_id: null })).toBe(false);
  expect(ruleCovers(rule({ kind: "tags", values: ["prod", "x"] }), monitor)).toBe(true);
});

it("describes scope and escalation, including deleted parts", () => {
  expect(
    describeScope(rule({ kind: "groups", values: ["g1", "g2"] }).config, [{ id: "g1", name: "Web" }]),
  ).toBe("Web, deleted group");
  const config = {
    ...defaultRule(),
    steps: [
      { delay_secs: 0, channel_ids: ["c1"] },
      { delay_secs: 600, channel_ids: ["c2"] },
      { delay_secs: 1200, channel_ids: [] },
    ],
  };
  expect(describeSteps(config, [{ id: "c1", name: "Ops" }])).toEqual([
    "At once: Ops",
    "After 10 minutes: deleted channel",
    "After 20 minutes: nobody",
  ]);
});
