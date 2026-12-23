<script lang="ts">
  import { eventNames } from "../lib/incidents";
  import type { EventKind } from "../lib/types";
  import { Checkbox, Field } from "../ui";

  interface Props {
    events: EventKind[];
    error?: string;
    label?: string;
    disabled?: boolean;
  }
  let { events = $bindable(), error, label = "Events", disabled = false }: Props = $props();
  const groups: { title: string; events: EventKind[] }[] = [
    {
      title: "Monitors",
      events: ["monitor.down", "monitor.up", "monitor.degraded", "certificate.expiring", "domain.expiring"],
    },
    {
      title: "Heartbeats and agents",
      events: ["heartbeat.missed", "heartbeat.failed", "agent.offline", "agent.online"],
    },
    { title: "Incidents", events: ["incident.created", "incident.updated", "incident.resolved"] },
    {
      title: "Maintenance",
      events: ["maintenance.scheduled", "maintenance.started", "maintenance.completed"],
    },
    { title: "Providers", events: ["provider.incident", "provider.maintenance", "provider.resolved"] },
  ];
</script>

<Field {label} group {error}>
  <div class="groups">
    {#each groups as g (g.title)}
      <div role="group" aria-label={g.title}>
        <div class="title">{g.title}</div>
        {#each g.events as e (e)}
          <Checkbox
            {disabled}
            checked={events.includes(e)}
            onchange={(on) => (events = on ? [...events, e] : events.filter((x) => x !== e))}
          >
            {eventNames[e]}
          </Checkbox>
        {/each}
      </div>
    {/each}
  </div>
</Field>

<style>
  .groups {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: var(--sp-4);
  }
  .groups > div {
    display: grid;
    align-content: start;
    gap: 5px;
  }
  .title {
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
</style>
