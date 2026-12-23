<script lang="ts">
  import type { ScheduleWindow } from "../lib/types";
  import { Button, IconButton } from "../ui";

  interface Props {
    windows?: ScheduleWindow[];
    disabled?: boolean;
    addLabel?: string;
  }
  let { windows = $bindable([]), disabled = false, addLabel = "Add time window" }: Props = $props();
  const days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

  function toggle(window: ScheduleWindow, day: number) {
    window.days = window.days.includes(day)
      ? window.days.filter((d) => d !== day)
      : [...window.days, day].sort((a, b) => a - b);
    windows = [...windows];
  }
</script>

<div class="stack tight">
  {#each windows as window, i (i)}
    <div class="window" role="group" aria-label="Time window {i + 1}">
      <div class="days">
        {#each days as name, d (name)}
          <button
            type="button"
            aria-pressed={window.days.includes(d + 1)}
            {disabled}
            onclick={() => toggle(window, d + 1)}
          >
            <span aria-hidden="true">{name.slice(0, 2)}</span><span class="sr-only">{name}</span>
          </button>
        {/each}
      </div>
      <div class="row">
        <input class="ui-control num" type="time" aria-label="From" {disabled} bind:value={window.start} />
        <span class="muted">to</span>
        <input class="ui-control num" type="time" aria-label="Until" {disabled} bind:value={window.end} />
        <IconButton
          icon="trash"
          label="Remove time window"
          {disabled}
          onclick={() => (windows = windows.filter((_, k) => k !== i))}
        />
      </div>
      {#if window.end <= window.start}
        <span class="faint small">Ends the next day</span>
      {/if}
      {#if window.days.length === 0}<span class="warn small">Choose at least one day</span>{/if}
    </div>
  {/each}
  <div>
    <Button
      size="sm"
      icon="plus"
      {disabled}
      onclick={() => (windows = [...windows, { days: [1, 2, 3, 4, 5], start: "09:00", end: "17:00" }])}
    >
      {addLabel}
    </Button>
  </div>
</div>

<style>
  .window {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2) var(--sp-3);
  }
  .days {
    display: flex;
    gap: 2px;
  }
  .days button {
    width: 32px;
    height: var(--control-h);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    font-size: var(--fs-sm);
    color: var(--text-2);
    cursor: pointer;
  }
  .days button[aria-pressed="true"] {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent-text);
    font-weight: 550;
  }
  input {
    width: 128px;
  }
  .warn {
    color: var(--down);
  }
</style>
