import { expect, it } from "vitest";
import { actionNames, automationProblems, describeTrigger, newAction, type ActionKind } from "./automations";
import type { AutomationConfig } from "./types";

const config = (change: Partial<AutomationConfig>): AutomationConfig => ({
  trigger: { kind: "event", events: ["monitor.down"] },
  conditions: [],
  actions: [{ kind: "resolve_incident", message: "" }],
  cooldown_secs: 0,
  ...change,
});

it("accepts a complete automation", () => {
  expect(automationProblems("Restart", config({}))).toEqual({});
});

it("names each gap", () => {
  const actions = [newAction("http"), newAction("notify"), newAction("run_checks"), newAction("plugin")];
  expect(
    Object.keys(
      automationProblems(
        " ",
        config({ trigger: { kind: "schedule", cron: "daily", timezone: "UTC" }, actions }),
      ),
    ).sort(),
  ).toEqual([
    "actions.0.url",
    "actions.1.channel_id",
    "actions.2.monitor_ids",
    "actions.3.plugin",
    "cron",
    "name",
  ]);
  expect(automationProblems("a", config({ actions: [] }))).toHaveProperty("actions");
});

it("starts every kind of step with its own fields", () => {
  for (const kind of Object.keys(actionNames) as ActionKind[]) expect(newAction(kind).kind).toBe(kind);
});

it("describes triggers", () => {
  expect(describeTrigger({ kind: "event", events: ["monitor.down"] })).toBe("When: monitor goes down");
  expect(describeTrigger({ kind: "event", events: ["monitor.down", "monitor.up"] })).toBe(
    "On 2 kinds of event",
  );
});
