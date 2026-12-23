<script lang="ts">
  import { untrack } from "svelte";
  import { getField } from "../ui/field";

  interface Props {
    /** Seconds, or null when empty. */
    value?: number | null;
    min?: number;
    disabled?: boolean;
    placeholder?: string;
    units?: readonly ("seconds" | "minutes" | "hours" | "days")[];
    label?: string;
  }
  let {
    value = $bindable(),
    min = 0,
    disabled = false,
    placeholder,
    units = ["seconds", "minutes", "hours"],
    label,
  }: Props = $props();
  const field = getField();
  const factors = { seconds: 1, minutes: 60, hours: 3600, days: 86400 } as const;

  // The largest unit that divides the value evenly; afterwards the user's choice stays.
  let unit = $state(
    untrack(() => [...units].reverse().find((u) => value && value % factors[u] === 0) ?? units[0]),
  );
  const shown = $derived(value == null ? "" : Number((value / factors[unit]).toFixed(4)));

  function input(raw: string) {
    value = raw === "" ? null : Math.round(Number(raw) * factors[unit]);
  }
</script>

<div class="duration">
  <input
    id={field?.id}
    aria-describedby={field?.describedBy}
    aria-invalid={field?.invalid || undefined}
    aria-label={field ? undefined : label}
    class="ui-control num"
    type="number"
    min={min / factors[unit]}
    step="any"
    {disabled}
    {placeholder}
    value={shown}
    oninput={(event) => input(event.currentTarget.value)}
  />
  <select
    class="ui-control"
    aria-label="Unit"
    {disabled}
    value={unit}
    onchange={(event) => {
      const amount = value == null ? null : value / factors[unit];
      unit = event.currentTarget.value as typeof unit;
      value = amount === null ? null : Math.round(amount * factors[unit]);
    }}
  >
    {#each units as u (u)}<option value={u}>{u}</option>{/each}
  </select>
</div>

<style>
  .duration {
    display: flex;
    max-width: 240px;
  }
  input {
    min-width: 0;
    border-radius: var(--radius) 0 0 var(--radius);
    appearance: textfield;
  }
  input::-webkit-inner-spin-button {
    display: none;
  }
  select {
    width: auto;
    margin-left: -1px;
    border-radius: 0 var(--radius) var(--radius) 0;
    background: var(--surface-2);
    cursor: pointer;
  }
  option {
    background: var(--surface);
  }
</style>
