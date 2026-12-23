<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { plural } from "../../lib/format";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { ChannelKind, NotificationChannel, NotificationRule, TestOutcome } from "../../lib/types";
  import {
    Button,
    Callout,
    confirm,
    EmptyState,
    Menu,
    StatusDot,
    Switch,
    Table,
    Tabs,
    toast,
  } from "../../ui";
  import ChannelDialog from "./ChannelDialog.svelte";
  import { notificationTabs } from "./tabs";

  const base = session.base;
  const canWrite = $derived(session.can("notifications:write"));
  const source = new Resource(
    async (signal) => {
      const [channels, rules, kinds] = await Promise.all([
        all<NotificationChannel>(`${base}/channels`),
        all<NotificationRule>(`${base}/rules`),
        api.get<ChannelKind[]>(`${base}/channel-kinds`, undefined, { signal }),
      ]);
      return { channels, rules, kinds };
    },
    { collections: ["channels", "rules", "plugins"] },
  );
  let target = $state.raw<NotificationChannel | "new">();
  let testing = $state<string>();
  const usedBy = (id: string) =>
    source.data?.rules.filter((r) => r.config.steps.some((s) => s.channel_ids.includes(id))) ?? [];

  async function test(c: NotificationChannel) {
    testing = c.id;
    try {
      const result = await api.post<TestOutcome>(`${base}/channels/${c.id}/test`);
      if (result.ok) toast.success(`Test message sent to ${c.name}.`);
      else toast.error(result.message);
    } catch (error) {
      toast.error(error);
    }
    testing = undefined;
    void source.refetch();
  }
  async function toggle(c: NotificationChannel, enabled: boolean) {
    await api.patch(`${base}/channels/${c.id}`, { enabled }).catch(toast.error);
    void source.refetch();
  }
  async function remove(c: NotificationChannel) {
    const rules = usedBy(c.id);
    const ok = await confirm({
      title: `Delete ${c.name}?`,
      message: rules.length
        ? `${plural(rules.length, "rule")} stop sending to it: ${rules.map((r) => r.name).join(", ")}.`
        : "No rule uses this channel.",
      confirmLabel: "Delete channel",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/channels/${c.id}`).catch(toast.error);
    void source.refetch();
  }
</script>

<PageHeader title="Notifications">
  {#snippet actions()}
    {#if canWrite}<Button
        variant="primary"
        icon="plus"
        disabled={!source.data}
        onclick={() => (target = "new")}
      >
        Create channel
      </Button>{/if}
  {/snippet}
</PageHeader>
<div class="stack">
  <Tabs label="Notifications" items={notificationTabs} value="channels" />
  <Loadable {source} what="channels">
    {#snippet children({ channels, rules, kinds })}
      {#if channels.length}
        {#if !rules.some((r) => r.enabled)}
          <Callout tone="warning" title="No rule is active, so nobody receives alerts">
            A channel says where messages go. A rule decides which events are sent and when.
            {#snippet action()}{#if canWrite}<Button size="sm" href="/notifications/rules/new">
                  Create rule
                </Button>{/if}{/snippet}
          </Callout>
        {/if}
        <Table caption="Notification channels">
          {#snippet head()}<tr>
              <th>Channel</th><th class="md">Type</th><th>Last delivery</th><th class="lg">Used by</th><th
                class="min"
              >
                Active
              </th><th></th>
            </tr>{/snippet}
          {#each channels as c (c.id)}
            {const used = $derived(usedBy(c.id))}
            <tr>
              <td><span class="name">{c.name}</span></td>
              <td class="md muted">{kinds.find((k) => k.kind === c.kind)?.name ?? c.kind}</td>
              <td>
                {#if c.last_error}<StatusDot status="down" label="Failed" />
                  <div class="small muted err">{c.last_error}</div>
                {:else if c.last_success_at}<StatusDot status="up" label="Delivered" />
                  <div class="small muted"><TimeAgo at={c.last_success_at} /></div>
                {:else}<span class="muted">Nothing sent yet</span>{/if}
              </td>
              <td class="lg">
                {#if used.length}{#each used as r, i (r.id)}{i ? ", " : ""}<a
                      href="/notifications/rules/{r.id}"
                    >
                      {r.name}
                    </a>{/each}{:else}<span class="muted">No rule</span>{/if}
              </td>
              <td class="min">
                <Switch
                  hideLabel
                  label="{c.name} is active"
                  checked={c.enabled}
                  disabled={!canWrite}
                  onchange={(on) => toggle(c, on)}
                />
              </td>
              <td class="actions">
                {#if canWrite}
                  <Button size="sm" loading={testing === c.id} onclick={() => test(c)}>Test</Button>
                  <Menu
                    label="Actions for {c.name}"
                    items={[
                      { label: "Edit", icon: "edit", onselect: () => (target = c) },
                      { label: "Delete", icon: "trash", danger: true, onselect: () => void remove(c) },
                    ]}
                  />
                {/if}
              </td>
            </tr>
          {/each}
        </Table>
      {:else}
        <EmptyState
          art="no-notifications"
          title="No channels yet"
          text="A channel is a place where alerts arrive, such as an email address, a chat room or a phone. Create one, then add it to a rule."
        >
          {#if canWrite}<Button variant="primary" onclick={() => (target = "new")}>
              Create channel
            </Button>{/if}
        </EmptyState>
      {/if}
      <ChannelDialog {kinds} bind:target onsaved={() => source.refetch()} />
    {/snippet}
  </Loadable>
</div>

<style>
  .name {
    font-weight: 550;
  }
  .err {
    max-width: 40ch;
    overflow-wrap: anywhere;
  }
</style>
