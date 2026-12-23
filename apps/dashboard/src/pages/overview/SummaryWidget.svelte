<script lang="ts">
  import { percent, plural } from "../../lib/format";
  import type { MonitorStatus, Overview } from "../../lib/types";
  import { StatusDot, statusLabels } from "../../ui";

  interface Props {
    data: Overview;
  }
  let { data }: Props = $props();
  const counts = $derived(data.counts);
  const order: MonitorStatus[] = ["down", "degraded", "maintenance", "pending", "paused", "up"];
  const present = $derived(order.filter((s) => counts[s] > 0));
  const headline = $derived.by((): { status: MonitorStatus; text: string } => {
    const active = counts.total - counts.paused;
    if (counts.down)
      return {
        status: "down",
        text: `${counts.down} of ${plural(counts.total, "monitor")} ${counts.down === 1 ? "is" : "are"} down`,
      };
    if (counts.degraded)
      return {
        status: "degraded",
        text: `${counts.degraded} of ${plural(counts.total, "monitor")} ${counts.degraded === 1 ? "is" : "are"} degraded`,
      };
    if (!active) return { status: "paused", text: "All monitors are paused" };
    if (counts.pending === active) return { status: "pending", text: "Waiting for the first results" };
    if (counts.up < active)
      return {
        status: counts.up ? "up" : "maintenance",
        text: `${counts.up} of ${plural(active, counts.paused ? "active monitor" : "monitor")} ${counts.up === 1 ? "is" : "are"} up`,
      };
    return {
      status: "up",
      text:
        active === 1
          ? "The monitor is up"
          : counts.paused
            ? `All ${active} active monitors are up`
            : `All ${active} monitors are up`,
    };
  });
</script>

<div class="summary">
  <div class="state">
    <p class="headline"><StatusDot status={headline.status} size={14} label={headline.text} /></p>
    <div class="bar" aria-hidden="true">
      {#each present as status (status)}<span class={status} style:flex-grow={counts[status]}></span>{/each}
    </div>
    <ul>
      {#each present as status (status)}
        <li>
          <a href="/monitors?status={status}">
            <StatusDot {status} label={statusLabels[status]} /><span class="num">{counts[status]}</span>
          </a>
        </li>
      {/each}
    </ul>
  </div>
  <dl>
    <div>
      <dt>Uptime, 24 hours</dt>
      <dd>{percent(data.uptime_24h)}</dd>
    </div>
    <div>
      <dt>Uptime, 30 days</dt>
      <dd>{percent(data.uptime_30d)}</dd>
    </div>
  </dl>
</div>

<style>
  .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--sp-4) var(--sp-7);
    padding: 2px 0 var(--sp-3);
  }
  .state {
    flex: 1 1 380px;
    min-width: 0;
  }
  .headline {
    font-size: var(--fs-2xl);
    font-weight: 620;
    letter-spacing: -0.02em;
    line-height: 1.25;
  }
  .headline :global(.status) {
    gap: 11px;
    white-space: normal;
  }
  .bar {
    display: flex;
    gap: 2px;
    height: 8px;
    margin: 14px 0 10px;
    border-radius: 4px;
    overflow: hidden;
  }
  .bar span {
    min-width: 6px;
    background: var(--pending);
  }
  .bar .up {
    background: var(--up);
  }
  .bar .degraded {
    background: var(--degraded);
  }
  .bar .down {
    background: var(--down);
  }
  .bar .maintenance {
    background: var(--maintenance);
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 2px var(--sp-5);
  }
  a {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-height: 26px;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  a .num {
    color: var(--text);
    font-weight: 600;
  }
  dl {
    display: flex;
    gap: var(--sp-6);
  }
  dt {
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  dd {
    font-size: var(--fs-xl);
    font-weight: 600;
    letter-spacing: -0.015em;
    line-height: 1.5;
  }
</style>
