<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import { dateTime, duration } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import type { HeartbeatRecord } from "../../lib/types";
  import { Badge, StatusDot } from "../../ui";

  interface Props {
    base: string;
  }
  let { base }: Props = $props();
  const list = new PagedList<HeartbeatRecord>(() => ({ path: `${base}/heartbeats` }), {
    collections: ["monitors", "heartbeats"],
  });
  const phases = { start: "Started", success: "Finished", fail: "Failed" };
</script>

<PagedTable
  {list}
  caption="Received heartbeats, newest first"
  what="heartbeats"
  emptyTitle="No heartbeat received yet"
  emptyText="The monitor stays pending until the first one arrives. Open Integration for commands that send it."
>
  {#snippet head()}
    <tr>
      <th>Time</th><th>Event</th><th class="right">Run time</th><th class="right lg">Exit code</th><th
        class="md"
      >
        Message
      </th><th class="lg">From</th>
    </tr>
  {/snippet}
  {#snippet row(h)}
    <tr>
      <td class="min">{dateTime(h.at)}</td>
      <td class="min">
        <StatusDot
          status={h.phase === "fail" ? "down" : h.phase === "start" ? "pending" : "up"}
          label={phases[h.phase]}
        />
      </td>
      <td class="right min">{h.duration_ms === null ? "–" : duration(h.duration_ms)}</td>
      <td class="right lg min">{h.exit_code ?? "–"}</td>
      <td class="md">{h.message || "–"}</td>
      <td class="lg min muted">
        {h.ip}
        {#if h.signed}<Badge>signed</Badge>{/if}
      </td>
    </tr>
  {/snippet}
</PagedTable>
