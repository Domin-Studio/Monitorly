<script lang="ts">
  import { dateTime } from "../../lib/format";
  import type { ProviderIncident } from "../../lib/types";
  import { StatusDot } from "../../ui";

  interface Props {
    items: ProviderIncident[];
  }
  let { items }: Props = $props();
</script>

{#if items.length}
  <ul>
    {#each items.slice(0, 5) as item (item.id)}
      <li>
        <StatusDot
          status={item.kind === "maintenance"
            ? "maintenance"
            : item.impact === "critical"
              ? "down"
              : "degraded"}
        />
        <div class="grow">
          <a href="/providers/announcements?provider={item.provider_id}">{item.title}</a>
          <p class="muted small">
            {item.state === "scheduled"
              ? `Starts ${dateTime(item.starts_at)}`
              : `Since ${dateTime(item.starts_at)}`}
          </p>
        </div>
      </li>
    {/each}
  </ul>
{:else}
  <p class="muted">Nothing announced by the providers you follow.</p>
{/if}

<style>
  li {
    display: flex;
    align-items: baseline;
    gap: 9px;
    padding: 7px 0;
  }
  li:first-child {
    padding-top: 0;
  }
  a {
    color: var(--text);
    font-weight: 500;
  }
</style>
