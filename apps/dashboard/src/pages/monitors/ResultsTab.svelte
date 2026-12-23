<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import { dateTime, latency } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { live } from "../../lib/live";
  import { failureNames } from "../../lib/monitors";
  import type { CheckResult, LocationState } from "../../lib/types";
  import { Select, StatusDot } from "../../ui";

  interface Props {
    base: string;
    id: string;
    locations: LocationState[];
  }
  let { base, id, locations }: Props = $props();
  let status = $state("");
  let location = $state("");
  const list = new PagedList<CheckResult>(() => ({ path: `${base}/results`, query: { status, location } }));
  $effect(() =>
    live.onMessage((m) => {
      // Only while the first page is shown: reloading would move rows away under the reader otherwise.
      if (m.type === "monitor_result" && m.monitor_id === id && list.items.length <= 50) void list.refetch();
    }),
  );
  const nameOf = (l: string) =>
    locations.find((x) => x.location === l)?.location_name ?? (l === "server" ? "Main server" : l);
</script>

<div class="filters">
  <Select
    aria-label="Status"
    size="sm"
    bind:value={status}
    options={[
      { value: "", label: "Any status" },
      { value: "up", label: "Up" },
      { value: "degraded", label: "Degraded" },
      { value: "down", label: "Down" },
    ]}
  />
  {#if locations.length > 1}
    <Select
      aria-label="Location"
      size="sm"
      bind:value={location}
      options={[
        { value: "", label: "All locations" },
        ...locations.map((l) => ({ value: l.location, label: l.location_name })),
      ]}
    />
  {/if}
</div>
<PagedTable
  {list}
  caption="Check results, newest first"
  what="results"
  emptyTitle="No results"
  emptyText="Results appear here after each check and are kept as long as the retention settings say."
>
  {#snippet head()}
    <tr>
      <th>Time</th><th>Status</th><th class="right">Response</th>{#if locations.length > 1}<th class="lg">
          Location
        </th>{/if}<th class="md">Message</th>
    </tr>
  {/snippet}
  {#snippet row(r)}
    <tr>
      <td class="min">{dateTime(r.at)}</td>
      <td class="min"><StatusDot status={r.status} label /></td>
      <td class="right min">{latency(r.latency_ms)}</td>
      {#if locations.length > 1}<td class="lg min">{nameOf(r.location)}</td>{/if}
      <td class="md">
        {r.message}{#if r.failure}{" "}<span class="muted">({failureNames[r.failure]})</span>{/if}
      </td>
    </tr>
  {/snippet}
</PagedTable>

<style>
  .filters {
    display: flex;
    gap: var(--sp-2);
  }
  .filters > :global(*) {
    width: 160px;
  }
</style>
