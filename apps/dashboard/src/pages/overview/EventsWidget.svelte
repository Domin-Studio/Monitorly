<script lang="ts">
  import EventList from "../../components/EventList.svelte";
  import type { MonitorlyEvent } from "../../lib/types";

  interface Props {
    events: MonitorlyEvent[];
  }
  let { events }: Props = $props();
</script>

{#if events.length}
  <EventList events={events.slice(0, 9)} />
{:else}
  <p class="muted">Status changes, incidents and maintenance appear here.</p>
{/if}
