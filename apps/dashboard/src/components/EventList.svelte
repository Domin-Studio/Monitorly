<script lang="ts">
  import { eventStatus } from "../lib/incidents";
  import type { MonitorlyEvent } from "../lib/types";
  import { StatusDot } from "../ui";
  import TimeAgo from "./TimeAgo.svelte";

  interface Props {
    events: MonitorlyEvent[];
  }
  let { events }: Props = $props();
  const href = (e: MonitorlyEvent) =>
    e.incident_id ? `/incidents/${e.incident_id}` : e.monitor ? `/monitors/${e.monitor.id}` : undefined;
</script>

<ul>
  {#each events as event (event.id)}
    <li>
      <StatusDot status={eventStatus(event.kind)} />
      <div class="grow">
        {#if href(event)}<a href={href(event)}>{event.title}</a>{:else}<span class="title">
            {event.title}
          </span>{/if}
        <p class="muted small">
          <TimeAgo at={event.at} />{#if event.message}<span>, {event.message}</span>{/if}
        </p>
      </div>
    </li>
  {/each}
</ul>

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
  a,
  .title {
    color: var(--text);
    font-weight: 500;
  }
  p,
  a {
    overflow-wrap: anywhere;
  }
</style>
