<script lang="ts">
  import { describeAssertion } from "../../lib/assertions";
  import { dateTime, interval } from "../../lib/format";
  import { kindName, target } from "../../lib/monitors";
  import type { CheckSpec, Monitor } from "../../lib/types";

  interface Props {
    monitor: Monitor;
  }
  let { monitor }: Props = $props();
  const s = $derived(monitor.settings);
  const secret = (text: string) => (/^\{\{secret:monitor\./.test(text) ? "Stored securely" : text);
  const label = (key: string) => key.replaceAll("_", " ").replace(/^./, (c) => c.toUpperCase());

  /** Everything that differs from "not set", in words. */
  function describe(spec: CheckSpec): [string, string][] {
    const skip = new Set(["type", "url", "host", "port", "steps", "headers", "auth", "assertions", "config"]);
    const rows: [string, string][] = [];
    if (spec.type === "steps")
      rows.push(
        ...spec.steps.map((x, i): [string, string] => [
          `Step ${i + 1}, ${x.name}`,
          `${x.request.method} ${x.request.url}`,
        ]),
      );
    if ("auth" in spec && spec.auth.kind !== "none")
      rows.push([
        "Authentication",
        { basic: "User name and password", bearer: "Bearer token", api_key: "Key in a header" }[
          spec.auth.kind
        ],
      ]);
    if ("headers" in spec)
      rows.push(
        ...spec.headers.map((h): [string, string] => [
          `Header ${h.name}`,
          h.sensitive ? secret(h.value) : h.value,
        ]),
      );
    if ("assertions" in spec && spec.assertions.length)
      rows.push(["Conditions", spec.assertions.map(describeAssertion).join("\n")]);
    if (spec.type === "database") rows.push(["Connection", "Stored securely"]);
    if (spec.type === "plugin") rows.push(["Plugin settings", JSON.stringify(spec.config, null, 2)]);
    for (const [key, value] of Object.entries(spec)) {
      if (skip.has(key) || value === null || value === "" || (Array.isArray(value) && !value.length))
        continue;
      if (key.endsWith("_secs") && typeof value === "number")
        rows.push([label(key.replace("_secs", "")), interval(value)]);
      else
        rows.push([
          label(key),
          typeof value === "boolean"
            ? value
              ? "Yes"
              : "No"
            : Array.isArray(value)
              ? value.join(", ")
              : String(value),
        ]);
    }
    return rows;
  }
  const rows = $derived<[string, string][]>([
    ["Type", kindName(monitor.spec.type)],
    ["Target", target(monitor.spec)],
    ...describe(monitor.spec),
    ...(monitor.spec.type === "heartbeat"
      ? []
      : ([
          ["Interval", interval(s.interval_secs)],
          ["Timeout", `${s.timeout_ms / 1000} seconds`],
          ["Retries", s.retries ? `${s.retries}, ${s.retry_interval_secs} seconds apart` : "None"],
          ["Thresholds", `Down after ${s.failure_threshold}, up after ${s.recovery_threshold}`],
          ...(s.locations.length > 1
            ? [
                [
                  "Reported down when",
                  { any: "Any location fails", majority: "Most locations fail", all: "All locations fail" }[
                    s.quorum
                  ],
                ],
              ]
            : []),
          [
            "Active hours",
            s.schedule.length ? `${s.schedule.length} weekly windows, ${s.schedule_timezone}` : "Always",
          ],
          ["Private addresses", s.allow_private ? "Allowed" : "Blocked"],
        ] as [string, string][])),
    ["Created", dateTime(monitor.created_at)],
    ["Last changed", dateTime(monitor.updated_at)],
    ["Monitor ID", monitor.id],
  ]);
</script>

<dl>
  {#each rows as [name, value], i (i)}
    <div>
      <dt>{name}</dt>
      <dd>{value || "–"}</dd>
    </div>
  {/each}
</dl>

<style>
  dl {
    columns: 2 380px;
    column-gap: var(--sp-7);
  }
  div {
    display: grid;
    grid-template-columns: 170px minmax(0, 1fr);
    gap: var(--sp-3);
    padding: 7px 0;
    border-bottom: 1px solid var(--border);
    break-inside: avoid;
  }
  dt {
    color: var(--text-2);
  }
  dd {
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  @media (max-width: 560px) {
    div {
      grid-template-columns: 120px minmax(0, 1fr);
    }
  }
</style>
