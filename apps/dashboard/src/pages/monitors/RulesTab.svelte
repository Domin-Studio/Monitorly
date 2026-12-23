<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import { all } from "../../lib/api";
  import { Resource } from "../../lib/resource.svelte";
  import { describeSteps, ruleCovers } from "../../lib/rules";
  import { session } from "../../lib/session.svelte";
  import type { Monitor, NotificationChannel, NotificationRule } from "../../lib/types";
  import { Badge, Button, EmptyState } from "../../ui";

  interface Props {
    monitor: Monitor;
  }
  let { monitor }: Props = $props();
  const source = new Resource(
    async () => {
      const [rules, channels] = await Promise.all([
        all<NotificationRule>(`${session.base}/rules`),
        all<NotificationChannel>(`${session.base}/channels`),
      ]);
      return { rules, channels };
    },
    { collections: ["rules", "channels"] },
  );
</script>

<Loadable {source} what="notification rules" rows={3}>
  {#snippet children({ rules, channels })}
    {const matching = $derived(rules.filter((r) => ruleCovers(r, monitor)))}
    {#if matching.length}
      <ul>
        {#each matching as rule (rule.id)}
          <li>
            <div class="row">
              <a href="/notifications/rules/{rule.id}">{rule.name}</a>
              {#if !rule.enabled}<Badge>Off</Badge>{/if}
              {#if rule.config.min_severity === "critical"}<Badge>Critical only</Badge>{/if}
            </div>
            <p class="muted small">{describeSteps(rule.config, channels).join(". ")}</p>
          </li>
        {/each}
      </ul>
    {:else}
      <EmptyState compact title="Nobody is told about this monitor" text="No notification rule covers it.">
        {#if session.can("notifications:write")}<Button href="/notifications/rules/new?monitor={monitor.id}">
            Create rule
          </Button>{/if}
      </EmptyState>
    {/if}
  {/snippet}
</Loadable>

<style>
  li {
    padding: 9px 0;
    border-bottom: 1px solid var(--border);
  }
  li a {
    font-weight: 550;
  }
</style>
