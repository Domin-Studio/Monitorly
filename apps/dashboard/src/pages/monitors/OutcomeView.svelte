<script lang="ts">
  import { dateTime, latency } from "../../lib/format";
  import { failureNames } from "../../lib/monitors";
  import type { CheckOutcome } from "../../lib/types";
  import { StatusDot, statusLabels } from "../../ui";

  interface Props {
    outcome: CheckOutcome;
  }
  let { outcome }: Props = $props();
  const label = (key: string) => key.replaceAll("_", " ").replace(/^./, (c) => c.toUpperCase());
  const show = (key: string, value: unknown) =>
    key.endsWith("_at") && typeof value === "number"
      ? dateTime(value)
      : typeof value === "object"
        ? JSON.stringify(value)
        : String(value);
</script>

<div class="outcome" role="status">
  <div class="row">
    <StatusDot status={outcome.status} label={statusLabels[outcome.status]} />
    <span class="num">{latency(outcome.latency_ms)}</span>
  </div>
  <p>
    {outcome.message}{#if outcome.failure}{" "}<span class="muted">
        ({failureNames[outcome.failure]})
      </span>{/if}
  </p>
  {#if Object.keys(outcome.details ?? {}).length}
    <dl>
      {#each Object.entries(outcome.details ?? {}) as [key, value] (key)}
        <dt>{label(key)}</dt>
        <dd>{show(key, value)}</dd>
      {/each}
    </dl>
  {/if}
</div>

<style>
  .outcome {
    display: grid;
    gap: 6px;
  }
  .row {
    justify-content: space-between;
    font-weight: 600;
  }
  p {
    overflow-wrap: anywhere;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 3px 14px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
  }
  dt {
    color: var(--text-2);
  }
  dd {
    text-align: right;
    overflow-wrap: anywhere;
  }
</style>
