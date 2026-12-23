<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all } from "../../lib/api";
  import { interval } from "../../lib/format";
  import { byUrgency } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Monitor, SpecOf } from "../../lib/types";
  import { Button, EmptyState, StatusDot, Table } from "../../ui";

  const list = new Resource(() => all<Monitor>(`${session.base}/monitors`, { kind: "heartbeat" }), {
    collections: ["monitors", "heartbeats"],
    when: (m) => m.type === "event",
  });
  const canWrite = $derived(session.can("monitors:write"));
  const specOf = (m: Monitor) => m.spec as SpecOf<"heartbeat">;
</script>

<PageHeader
  title="Heartbeats"
  description="Jobs that report in. When one stays silent for too long, or reports a failure, you are told."
>
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" href="/monitors/new?type=heartbeat">
        Create heartbeat
      </Button>{/if}
  {/snippet}
</PageHeader>

<Loadable source={list} what="heartbeats">
  {#snippet children(monitors)}
    {#if monitors.length}
      <Table caption="Heartbeats">
        {#snippet head()}
          <tr>
            <th class="min">Status</th><th>Name</th><th class="md">Expected</th><th class="lg">
              Grace period
            </th><th class="right wide">Last heartbeat</th><th><span class="sr-only">Actions</span></th>
          </tr>
        {/snippet}
        {#each [...monitors].sort(byUrgency) as m (m.id)}
          {const spec = $derived(specOf(m))}
          <tr class="clickable">
            <td class="min"><StatusDot status={m.status} label /></td>
            <td class="name">
              <a class="cover" href="/monitors/{m.id}">{m.name}</a>
              <div class="muted small">
                {m.status === "pending" ? "Waiting for the first heartbeat" : m.last_message}
              </div>
              <div class="muted small narrow"><TimeAgo at={m.last_check_at} /></div>
            </td>
            <td class="md">
              {#if spec.cron}<code>{spec.cron}</code>
                <div class="muted small">{spec.timezone?.replaceAll("_", " ")}</div>{:else}Every {interval(
                  spec.interval_secs,
                )}{/if}
            </td>
            <td class="lg">{interval(spec.grace_secs)}</td>
            <td class="right min wide"><TimeAgo at={m.last_check_at} /></td>
            <td class="actions"><Button size="sm" href="/heartbeats/{m.id}">Integration</Button></td>
          </tr>
        {/each}
      </Table>
    {:else}
      <EmptyState
        art="no-monitors"
        title="No heartbeats yet"
        text="Let a cron job, backup or script call Monitorly when it finishes. If the call is missing or reports an error, the monitor goes down. A new heartbeat stays pending until the first call arrives."
      >
        {#if canWrite}<Button variant="primary" href="/monitors/new?type=heartbeat">
            Create heartbeat
          </Button>{/if}
      </EmptyState>
    {/if}
  {/snippet}
</Loadable>

<style>
  .name a {
    color: var(--text);
    font-weight: 550;
  }
</style>
