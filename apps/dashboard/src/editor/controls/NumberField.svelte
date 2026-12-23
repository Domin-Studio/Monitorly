<script lang="ts">
  import { Field } from "../../ui";

  interface Props {
    label: string;
    value: number;
    min: number;
    max: number;
    step?: number;
    unit?: string;
    help?: string;
    onchange: (value: number) => void;
  }
  let { label, value, min, max, step = 1, unit = "px", help, onchange }: Props = $props();
  const id = $props.id();
  // While typing, the text may pass through values outside the range.
  let draft = $state<string>();

  const clamp = (n: number) => Math.min(max, Math.max(min, Math.round(n)));
  function type(text: string) {
    draft = text;
    const n = Number(text);
    if (text !== "" && Number.isFinite(n) && n >= min && n <= max) onchange(Math.round(n));
  }
  function settle() {
    if (draft !== undefined && draft !== "" && Number.isFinite(Number(draft))) onchange(clamp(Number(draft)));
    draft = undefined;
  }
</script>

<Field {label} {help}>
  <div class="number">
    <input
      type="range"
      aria-labelledby="{id}-range"
      {min}
      {max}
      {step}
      {value}
      style:--at="{((value - min) / (max - min)) * 100}%"
      oninput={(event) => onchange(Number(event.currentTarget.value))}
    />
    <span id="{id}-range" class="sr-only">{label}, slider</span>
    <span class="box">
      <input
        type="number"
        class="ui-control num"
        aria-label="{label}{unit ? ` in ${unit === '%' ? 'percent' : unit}` : ''}"
        {min}
        {max}
        {step}
        value={draft ?? value}
        oninput={(event) => type(event.currentTarget.value)}
        onblur={settle}
        onkeydown={(event) => event.key === "Enter" && settle()}
      />
      {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
    </span>
  </div>
</Field>

<style>
  .number {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  input[type="range"] {
    appearance: none;
    flex: 1;
    min-width: 0;
    height: 24px;
    margin: 0;
    background: transparent;
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--accent) var(--at), var(--border-strong) var(--at));
  }
  input[type="range"]::-moz-range-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--accent) var(--at), var(--border-strong) var(--at));
  }
  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border: 2px solid var(--surface);
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  input[type="range"]::-moz-range-thumb {
    width: 12px;
    height: 12px;
    border: 2px solid var(--surface);
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .box {
    position: relative;
    flex: none;
    width: 68px;
  }
  .box input {
    appearance: textfield;
    height: 30px;
    padding: 0 26px 0 8px;
    text-align: right;
  }
  .box input::-webkit-inner-spin-button {
    display: none;
  }
  .unit {
    position: absolute;
    right: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--text-3);
    font-size: var(--fs-xs);
    pointer-events: none;
  }
</style>
