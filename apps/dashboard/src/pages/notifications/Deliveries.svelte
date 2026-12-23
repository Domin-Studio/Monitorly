<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { all, api } from "../../lib/api";
  import { dateTime } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { route } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Delivery, NotificationChannel } from "../../lib/types";
  import { Button, Select, StatusDot, Tabs, toast } from "../../ui";
  import { notificationTabs } from "./tabs";

  const status = $derived(route.query.get("status") ?? "");
  const channel = $derived(route.query.get("channel") ?? "");
  const list = new PagedList<Delivery>(
    () => ({ path: `${session.base}/deliveries`, query: { status, channel } }),
    { collections: ["deliveries"] },
  );
  const channels = new Resource(() => all<NotificationChannel>(`${session.base}/channels`));
  const canWrite = $derived(session.can("notifications:write"));
  const marks = {
    pending: ["pending", "Waiting"],
    sent: ["up", "Sent"],
    failed: ["down", "Failed"],
    cancelled: ["paused", "Cancelled"],
  } as const;
  async function retry(d: Delivery) {
    try {
      await api.post(`${session.base}/deliveries/${d.id}/retry`);
      toast.success("The message is sent again.");
    } catch (error) {
      toast.error(error);
    }
    void list.refetch();
  }
</script>

<PageHeader title="Notifications" />
<div class="stack">
  <Tabs label="Notifications" items={notificationTabs} value="deliveries" />
  <div class="row wrap">
    <div class="select">
      <Select
        aria-label="State"
        value={status}
        options={[
          { value: "", label: "Any state" },
          ...Object.entries(marks).map(([value, [, label]]) => ({ value, label })),
        ]}
        onchange={(v) => route.setQuery({ status: v || null })}
      />
    </div>
    <div class="select">
      <Select
        aria-label="Channel"
        value={channel}
        options={[
          { value: "", label: "All channels" },
          ...(channels.data ?? []).map((c) => ({ value: c.id, label: c.name })),
        ]}
        onchange={(v) => route.setQuery({ channel: v || null })}
      />
    </div>
  </div>
  <PagedTable
    {list}
    caption="Deliveries"
    what="deliveries"
    emptyTitle={status || channel ? "No delivery matches these filters" : "Nothing sent yet"}
    emptyText={status || channel
      ? undefined
      : "Every message Monitorly sends is listed here, with the reason when it fails."}
  >
    {#snippet head()}<tr>
        <th class="wide">Time</th><th>State</th><th>Message</th><th class="md">Channel</th><th
          class="right lg"
        >
          Attempts
        </th><th></th>
      </tr>{/snippet}
    {#snippet row(d)}
      <tr>
        <td class="min wide">{dateTime(d.created_at)}</td>
        <td>
          <StatusDot status={marks[d.status][0]} label={marks[d.status][1]} />
          {#if d.status === "pending" && d.not_before > Date.now()}<div class="small muted">
              from {dateTime(d.not_before)}
            </div>{/if}
        </td>
        <td>
          {d.title}{#if d.last_error && d.status !== "sent"}<div class="small error">{d.last_error}</div>{/if}
          <div class="small muted narrow">{dateTime(d.created_at)}</div>
        </td>
        <td class="md">{d.channel_name}</td>
        <td class="right lg">{d.attempts}</td>
        <td class="actions">
          {#if canWrite && d.status === "failed"}<Button size="sm" onclick={() => retry(d)}>
              Send again
            </Button>{/if}
        </td>
      </tr>
    {/snippet}
  </PagedTable>
</div>

<style>
  .select {
    width: 190px;
  }
  .error {
    color: var(--down-text);
    overflow-wrap: anywhere;
  }
</style>
