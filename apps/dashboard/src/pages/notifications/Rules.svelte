<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { all, api } from "../../lib/api";
  import { plural } from "../../lib/format";
  import { eventNames } from "../../lib/incidents";
  import { Resource } from "../../lib/resource.svelte";
  import { describeScope, describeSteps } from "../../lib/rules";
  import { session } from "../../lib/session.svelte";
  import type { MonitorGroup, NotificationChannel, NotificationRule } from "../../lib/types";
  import { Button, EmptyState, Switch, Table, Tabs, toast } from "../../ui";
  import { notificationTabs } from "./tabs";

  const base = session.base;
  const canWrite = $derived(session.can("notifications:write"));
  const source = new Resource(
    async () => {
      const [rules, channels, groups] = await Promise.all([
        all<NotificationRule>(`${base}/rules`),
        all<NotificationChannel>(`${base}/channels`),
        all<MonitorGroup>(`${base}/groups`),
      ]);
      return { rules, channels, groups };
    },
    { collections: ["rules", "channels", "groups"] },
  );
  async function toggle(r: NotificationRule, enabled: boolean) {
    await api.patch(`${base}/rules/${r.id}`, { enabled }).catch(toast.error);
    void source.refetch();
  }
</script>

<PageHeader title="Notifications">
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" href="/notifications/rules/new">
        Create rule
      </Button>{/if}
  {/snippet}
</PageHeader>
<div class="stack">
  <Tabs label="Notifications" items={notificationTabs} value="rules" />
  <Loadable {source} what="rules">
    {#snippet children({ rules, channels, groups })}
      {#if rules.length}
        <Table caption="Notification rules">
          {#snippet head()}<tr>
              <th>Rule</th><th class="md">Applies to</th><th class="lg">Events</th><th>Who is told</th><th
                class="min"
              >
                Active
              </th>
            </tr>{/snippet}
          {#each rules as r (r.id)}
            <tr>
              <td>
                <a class="name" href="/notifications/rules/{r.id}">
                  {r.name}
                </a>{#if r.config.min_severity !== "info"}<div class="small muted">
                    {r.config.min_severity === "critical" ? "Critical only" : "Warnings and critical"}
                  </div>{/if}
              </td>
              <td class="md">{describeScope(r.config, groups)}</td>
              <td class="lg muted" title={r.config.events.map((e) => eventNames[e]).join("\n")}>
                {plural(r.config.events.length, "event")}
              </td>
              <td>
                {#each describeSteps(r.config, channels) as step, i (i)}<div>{step}</div>{/each}
              </td>
              <td class="min">
                <Switch
                  hideLabel
                  label="{r.name} is active"
                  checked={r.enabled}
                  disabled={!canWrite}
                  onchange={(on) => toggle(r, on)}
                />
              </td>
            </tr>
          {/each}
        </Table>
      {:else}
        <EmptyState
          art="no-notifications"
          title="No rules yet"
          text="A rule decides which events are sent to which channels. It can wait, escalate to more people and stay quiet at night."
        >
          {#if canWrite}<Button variant="primary" href="/notifications/rules/new">Create rule</Button>{/if}
        </EmptyState>
      {/if}
    {/snippet}
  </Loadable>
</div>

<style>
  .name {
    color: var(--text);
    font-weight: 550;
  }
</style>
