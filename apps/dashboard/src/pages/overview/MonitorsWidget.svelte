<script lang="ts">
  import UptimeBars from "../../charts/UptimeBars.svelte";
  import { clock } from "../../lib/clock.svelte";
  import { latency, plural, time } from "../../lib/format";
  import { byUrgency } from "../../lib/monitors";
  import type { OverviewMonitor } from "../../lib/types";
  import { StatusDot, Table } from "../../ui";

  interface Props {
    monitors: OverviewMonitor[];
  }
  let { monitors }: Props = $props();
  const limit = 12;
  const shown = $derived([...monitors].sort(byUrgency).slice(0, limit));
  const HOUR = 3_600_000;
  const bars = $derived((m: OverviewMonitor) =>
    m.bars.map((pct, i) => {
      const start = clock.now - (m.bars.length - i) * HOUR;
      return { pct, label: `${time(start)} to ${time(start + HOUR)}` };
    }),
  );
</script>

<Table caption="Monitors, problems first" dense>
  {#snippet head()}
    <tr><th>Name</th><th class="hours">Last 24 hours</th><th class="right">Response</th></tr>
  {/snippet}
  {#each shown as m (m.id)}
    <tr class="clickable">
      <td class="name">
        <div class="row">
          <StatusDot status={m.status} /><a class="cover truncate" href="/monitors/{m.id}">{m.name}</a>
        </div>
      </td>
      <td class="hours"><UptimeBars bars={bars(m)} label="{m.name}, last 24 hours" height={20} /></td>
      <td class="right min">{latency(m.latency_ms)}</td>
    </tr>
  {/each}
</Table>
{#if monitors.length > limit}
  <p class="more"><a href="/monitors">Show all {plural(monitors.length, "monitor")}</a></p>
{/if}

<style>
  .name {
    max-width: 0;
    width: 46%;
  }
  .name a {
    color: var(--text);
    font-weight: 500;
  }
  .more {
    padding-top: var(--sp-3);
    font-size: var(--fs-sm);
  }
  @media (max-width: 760px) {
    .name {
      width: 58%;
    }
  }
</style>
