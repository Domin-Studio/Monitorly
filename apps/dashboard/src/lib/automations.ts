import { cronParts } from "./cron";
import { interval, plural } from "./format";
import { eventNames } from "./incidents";
import type { AutomationAction, AutomationConfig, AutomationTrigger } from "./types";

export type ActionKind = AutomationAction["kind"];
export const actionNames: Record<ActionKind, string> = {
  http: "Send an HTTP request",
  notify: "Send a message to a channel",
  create_incident: "Open an incident",
  resolve_incident: "Resolve the incident",
  pause_monitors: "Pause monitors",
  resume_monitors: "Resume monitors",
  run_checks: "Check monitors now",
  start_maintenance: "Start maintenance",
  plugin: "Run a plugin step",
};

export function newAction(kind: ActionKind): AutomationAction {
  switch (kind) {
    case "http":
      return { kind, method: "POST", url: "", headers: [], body: "", allow_private: false };
    case "notify":
      return { kind, channel_id: "", title: "{{event.title}}", message: "{{event.message}}" };
    case "create_incident":
      return { kind, title: "{{event.title}}", message: "{{event.message}}", severity: "major" };
    case "resolve_incident":
      return { kind, message: "The problem is over." };
    case "start_maintenance":
      return { kind, monitor_ids: [], title: "Maintenance", duration_secs: 3600 };
    case "plugin":
      return { kind, plugin_id: "", action: "", input: {} };
    default:
      return { kind, monitor_ids: [] };
  }
}

/** Event fields offered for conditions and placeholders; any other path can be typed. */
export const eventFields: readonly { path: string; label: string }[] = [
  { path: "title", label: "Title" },
  { path: "message", label: "Message" },
  { path: "severity", label: "Severity: info, warning or critical" },
  { path: "kind", label: "Event, such as monitor.down" },
  { path: "monitor.name", label: "Name of the monitor" },
  { path: "monitor.target", label: "What the monitor checks" },
  { path: "monitor.kind", label: "Monitor type" },
  { path: "monitor.tags", label: "Tags of the monitor" },
  { path: "url", label: "Link to the event" },
  { path: "data", label: "Everything else, or the body sent to the webhook" },
];

export function describeTrigger(trigger: AutomationTrigger): string {
  if (trigger.kind === "webhook") return "When its address is called";
  if (trigger.kind === "schedule") return `On schedule: ${trigger.cron}`;
  if (trigger.events.length === 1) return `When: ${eventNames[trigger.events[0]].toLowerCase()}`;
  return `On ${plural(trigger.events.length, "kind")} of event`;
}

export function automationProblems(name: string, config: AutomationConfig): Record<string, string> {
  const out: Record<string, string> = {};
  const { trigger } = config;
  if (!name.trim()) out.name = "Enter a name.";
  if (trigger.kind === "event" && !trigger.events.length) out.events = "Select at least one event.";
  if (trigger.kind === "schedule" && cronParts(trigger.cron) === null)
    out.cron = "Enter five fields: minute, hour, day, month and weekday.";
  config.conditions.forEach((c, i) => {
    if (!c.field.trim()) out[`conditions.${i}`] = "Enter a field.";
  });
  if (!config.actions.length) out.actions = "Add at least one step.";
  config.actions.forEach((a, i) => {
    const at = `actions.${i}`;
    if (a.kind === "http" && !a.url.includes("{{") && !/^https?:\/\/\S+$/.test(a.url.trim()))
      out[`${at}.url`] = "Enter an address that starts with https://.";
    if (a.kind === "notify" && !a.channel_id) out[`${at}.channel_id`] = "Select a channel.";
    if ("title" in a && !a.title.trim()) out[`${at}.title`] = "Enter a title.";
    if ("monitor_ids" in a && !a.monitor_ids.length)
      out[`${at}.monitor_ids`] = "Select at least one monitor.";
    if (a.kind === "start_maintenance" && a.duration_secs < 60)
      out[`${at}.duration`] = `At least ${interval(60)}.`;
    if (a.kind === "plugin" && !a.action) out[`${at}.plugin`] = "Select a step.";
  });
  return out;
}
