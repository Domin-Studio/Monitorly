<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { all } from "../../lib/api";
  import { clock } from "../../lib/clock.svelte";
  import { dateTime, duration, plural } from "../../lib/format";
  import { incidentStatusNames } from "../../lib/incidents";
  import { PagedList } from "../../lib/list.svelte";
  import { route } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Incident, Monitor } from "../../lib/types";
  import { Button, EmptyState, Segmented, StatusDot, Tabs } from "../../ui";
  import SeverityBadge from "./SeverityBadge.svelte";
  import { incidentTabs } from "./tabs";

  const filter = $derived(route.query.get("state") ?? "");
  const list = new PagedList<Incident>(
    () => ({ path: `${session.base}/incidents`, query: { state: filter } }),
    { collections: ["incidents"] },
  );
  const monitors = new Resource(() => all<Monitor>(`${session.base}/monitors`));
  const names = $derived(new Map((monitors.data ?? []).map((m) => [m.id, m.name])));
  const canWrite = $derived(session.can("incidents:write"));
  const affected = (i: Incident) => {
    const known = i.monitor_ids.map((id) => names.get(id)).filter(Boolean);
    return known.length > 2
      ? `${known.slice(0, 2).join(", ")} and ${known.length - 2} more`
      : known.join(", ");
  };
</script>

<PageHeader title="Incidents">
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" href="/incidents/new">Report incident</Button>{/if}
  {/snippet}
</PageHeader>
<div class="stack">
  <Tabs label="Incidents" items={incidentTabs} value="incidents" />
  {#if list.loaded && !list.items.length && !filter}
    <EmptyState
      art="no-incidents"
      title="No incidents so far"
      text="Monitorly opens an incident when a monitor stays down, unless you turned that off. You can also report one yourself, for example for problems no monitor sees."
    />
  {:else}
    <div>
      <Segmented
        label="State"
        value={filter}
        options={[
          { value: "", label: "All" },
          { value: "open", label: "Open" },
          { value: "resolved", label: "Resolved" },
        ]}
        onchange={(v) => route.setQuery({ state: v || null })}
      />
    </div>
    <PagedTable
      {list}
      caption="Incidents"
      what="incidents"
      dense={false}
      emptyTitle={filter === "open" ? "No open incidents" : "No resolved incidents"}
    >
      {#snippet head()}
        <tr>
          <th>Incident</th><th>State</th><th class="md">Severity</th><th class="lg">Affected</th><th
            class="md"
          >
            Started
          </th><th class="right">Duration</th>
        </tr>
      {/snippet}
      {#snippet row(i)}
        <tr class="clickable">
          <td><a class="cover title" href="/incidents/{i.id}">{i.title}</a></td>
          <td>
            <StatusDot
              status={i.resolved_at ? "up" : i.severity === "minor" ? "degraded" : "down"}
              label={incidentStatusNames[i.status]}
            />
            {#if !i.resolved_at && i.acknowledged_by}<div class="small muted">
                Acknowledged by {i.acknowledged_by}
              </div>{/if}
          </td>
          <td class="md"><SeverityBadge severity={i.severity} /></td>
          <td class="lg muted">
            {affected(i) || (i.monitor_ids.length ? plural(i.monitor_ids.length, "monitor") : "–")}
          </td>
          <td class="md min">{dateTime(i.started_at)}</td>
          <td class="right min">{duration((i.resolved_at ?? clock.now) - i.started_at)}</td>
        </tr>
      {/snippet}
    </PagedTable>
  {/if}
</div>

<style>
  .title {
    color: var(--text);
    font-weight: 550;
  }
</style>
