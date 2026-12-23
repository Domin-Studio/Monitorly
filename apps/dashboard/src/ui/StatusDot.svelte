<script lang="ts" module>
  export type StatusKind = "up" | "degraded" | "down" | "maintenance" | "pending" | "paused";
  export const statusLabels: Record<StatusKind, string> = {
    up: "Up",
    degraded: "Degraded",
    down: "Down",
    maintenance: "Maintenance",
    pending: "Pending",
    paused: "Paused",
  };
</script>

<script lang="ts">
  interface Props {
    status: StatusKind;
    /** Text next to the mark; `true` uses the status name. */
    label?: string | boolean;
    size?: 10 | 12 | 14;
  }
  let { status, label = false, size = 10 }: Props = $props();
</script>

<!-- Every status has its own shape so that it can be told apart without colour. -->
<span class="status">
  <svg
    width={size}
    height={size}
    viewBox="0 0 10 10"
    class={status}
    role={label ? undefined : "img"}
    aria-label={label ? undefined : statusLabels[status]}
    aria-hidden={label ? "true" : undefined}
  >
    {#if status === "up"}<circle cx="5" cy="5" r="4" />
    {:else if status === "degraded"}<path d="M5 .9 9.5 9H.5z" />
    {:else if status === "down"}<rect x="1" y="1" width="8" height="8" rx="1.2" />
    {:else if status === "maintenance"}<circle class="line" cx="5" cy="5" r="3.5" /><path
        d="M5 1.5a3.5 3.5 0 0 1 0 7z"
      />
    {:else if status === "paused"}<path d="M1.8 1.3h2.2v7.4H1.8zM6 1.3h2.2v7.4H6z" />
    {:else}<circle class="line" cx="5" cy="5" r="3.5" />{/if}
  </svg>
  {#if label}<span>{label === true ? statusLabels[status] : label}</span>{/if}
</span>

<style>
  .status {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
  }
  svg {
    flex: none;
    fill: currentColor;
  }
  .line {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
  }
  .up {
    color: var(--up);
  }
  .degraded {
    color: var(--degraded);
  }
  .down {
    color: var(--down);
  }
  .maintenance {
    color: var(--maintenance);
  }
  .pending,
  .paused {
    color: var(--pending);
  }
</style>
