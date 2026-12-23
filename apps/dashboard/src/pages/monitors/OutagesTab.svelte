<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import { clock } from "../../lib/clock.svelte";
  import { dateTime, duration } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import type { ProviderIncident, StatusPeriod } from "../../lib/types";
  import { StatusDot } from "../../ui";

  interface Props {
    base: string;
    providers: ProviderIncident[];
  }
  let { base, providers }: Props = $props();
  const list = new PagedList<StatusPeriod>(() => ({ path: `${base}/periods` }), {
    collections: ["monitors"],
    limit: 100,
  });
  const outages = $derived(list.items.filter((p) => p.status === "down" || p.status === "degraded"));
</script>

<PagedTable
  {list}
  items={outages}
  caption="Outages"
  what="outages"
  emptyTitle="No outages recorded"
  emptyText="Periods in which the monitor is down or degraded are listed here with their cause."
>
  {#snippet head()}<tr>
      <th>Status</th><th>Started</th><th class="right">Duration</th><th class="md">Cause</th>
    </tr>{/snippet}
  {#snippet row(p)}
    {const related = $derived(providers.find((x) => x.id === p.provider_incident_id))}
    <tr>
      <td><StatusDot status={p.status} label /></td>
      <td>{dateTime(p.started_at)}</td>
      <td class="right">{duration((p.ended_at ?? clock.now) - p.started_at)}{p.ended_at ? "" : " so far"}</td>
      <td class="md">
        {p.reason || "–"}
        {#if related}<div class="muted small">During a provider incident: {related.title}</div>{/if}
      </td>
    </tr>
  {/snippet}
</PagedTable>
