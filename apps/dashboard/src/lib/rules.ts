import { interval, plural } from "./format";
import type { Monitor, NotificationRule, RuleConfig } from "./types";

/** Whether the scope of a rule covers this monitor. */
export function ruleCovers(
  rule: NotificationRule,
  monitor: Pick<Monitor, "id" | "group_id" | "tags">,
): boolean {
  const scope = rule.config.scope;
  switch (scope.kind) {
    case "everything":
      return true;
    case "monitors":
      return scope.values.includes(monitor.id);
    case "groups":
      return monitor.group_id !== null && scope.values.includes(monitor.group_id);
    case "tags":
      return monitor.tags.some((tag) => scope.values.includes(tag));
  }
}

export function describeScope(config: RuleConfig, groups: { id: string; name: string }[] = []): string {
  const scope = config.scope;
  if (scope.kind === "everything") return "All monitors";
  if (scope.kind === "monitors") return plural(scope.values.length, "monitor");
  if (scope.kind === "tags") return `Tagged ${scope.values.join(", ")}`;
  return scope.values.map((id) => groups.find((g) => g.id === id)?.name ?? "deleted group").join(", ");
}

/** One line per escalation step: `At once: Operations`, `After 10 minutes: On call`. */
export function describeSteps(config: RuleConfig, channels: { id: string; name: string }[]): string[] {
  return config.steps.map(
    (step) =>
      `${step.delay_secs ? `After ${interval(step.delay_secs)}` : "At once"}: ${
        step.channel_ids
          .map((id) => channels.find((c) => c.id === id)?.name ?? "deleted channel")
          .join(", ") || "nobody"
      }`,
  );
}

export const defaultRule = (): RuleConfig => ({
  events: [
    "monitor.down",
    "monitor.up",
    "heartbeat.missed",
    "heartbeat.failed",
    "certificate.expiring",
    "domain.expiring",
    "agent.offline",
  ],
  scope: { kind: "everything" },
  min_severity: "info",
  steps: [{ delay_secs: 0, channel_ids: [] }],
  repeat_secs: 0,
  group_secs: 0,
  quiet_hours: null,
  notify_recovery: true,
});
