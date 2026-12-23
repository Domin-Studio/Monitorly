<script lang="ts">
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { incidentStatusNames } from "../../lib/incidents";
  import type { Incident } from "../../lib/types";
  import SeverityBadge from "../incidents/SeverityBadge.svelte";

  interface Props {
    incidents: Incident[];
  }
  let { incidents }: Props = $props();
</script>

{#if incidents.length}
  <ul>
    {#each incidents as incident (incident.id)}
      <li>
        <div class="row wrap">
          <a class="title" href="/incidents/{incident.id}">{incident.title}</a>
          <SeverityBadge severity={incident.severity} />
        </div>
        <p class="muted small">
          {incidentStatusNames[incident.status]}, started <TimeAgo
            at={incident.started_at}
          />{#if !incident.acknowledged_at}, not acknowledged{/if}
        </p>
        {#if incident.updates[0]}<p class="message">{incident.updates[0].message}</p>{/if}
      </li>
    {/each}
  </ul>
{:else}
  <p class="muted">No open incidents.</p>
{/if}

<style>
  li {
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
  }
  li:first-child {
    padding-top: 2px;
  }
  li:last-child {
    border-bottom: 0;
    padding-bottom: 0;
  }
  .title {
    color: var(--text);
    font-weight: 600;
  }
  .message {
    margin-top: 4px;
    max-width: 80ch;
  }
</style>
