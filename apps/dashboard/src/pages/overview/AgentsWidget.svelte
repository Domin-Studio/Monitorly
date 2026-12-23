<script lang="ts">
  import TimeAgo from "../../components/TimeAgo.svelte";
  import type { Agent } from "../../lib/types";
  import { StatusDot } from "../../ui";

  interface Props {
    agents: Agent[];
  }
  let { agents }: Props = $props();
  const memory = (a: Agent) =>
    a.last_metrics?.memory_total
      ? Math.round((a.last_metrics.memory_used / a.last_metrics.memory_total) * 100)
      : 0;
</script>

{#if agents.length}
  <ul>
    {#each agents as agent (agent.id)}
      <li>
        <StatusDot
          status={!agent.enabled ? "paused" : agent.online ? "up" : agent.last_seen_at ? "down" : "pending"}
        />
        <div class="grow">
          <a href="/agents/{agent.id}">{agent.name}</a>
          <p class="muted small">
            {#if agent.online && agent.last_metrics}
              CPU {Math.round(agent.last_metrics.cpu_pct)}%, memory {memory(agent)}%
            {:else if agent.last_seen_at}Last seen <TimeAgo at={agent.last_seen_at} />{:else}Never connected{/if}
          </p>
        </div>
        <span class="faint small">{agent.location}</span>
      </li>
    {/each}
  </ul>
{:else}
  <p class="muted">
    All checks run from the main server. <a href="/agents">Add an agent</a> to check from other places or watch
    a host.
  </p>
{/if}

<style>
  li {
    display: flex;
    align-items: baseline;
    gap: 9px;
    padding: 6px 0;
  }
  li:first-child {
    padding-top: 0;
  }
  li a {
    color: var(--text);
    font-weight: 500;
  }
</style>
