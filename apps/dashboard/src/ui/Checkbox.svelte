<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";

  type Props = {
    checked?: boolean;
    indeterminate?: boolean;
    label?: string;
    help?: string;
    /** Rich label; use instead of `label`. */
    children?: Snippet;
    onchange?: (checked: boolean) => void;
  } & Omit<HTMLInputAttributes, "checked" | "onchange" | "type">;

  let {
    checked = $bindable(false),
    indeterminate = false,
    label,
    help,
    children,
    onchange,
    disabled,
    ...rest
  }: Props = $props();
</script>

<label class={["check", disabled && "disabled"]}>
  <span class="box">
    <input
      type="checkbox"
      {disabled}
      {...rest}
      bind:checked
      {indeterminate}
      onchange={() => onchange?.(checked)}
    />
    <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
      <path d={indeterminate ? "M2.5 6h7" : "M2.3 6.3l2.5 2.5L9.7 3.6"} />
    </svg>
  </span>
  {#if label || children}
    <span class="text">
      {#if children}{@render children()}{:else}{label}{/if}
      {#if help}<span class="help">{help}</span>{/if}
    </span>
  {/if}
</label>

<style>
  .check {
    display: inline-flex;
    gap: 8px;
    align-items: flex-start;
    cursor: pointer;
    min-width: 0;
  }
  .disabled {
    cursor: not-allowed;
    color: var(--text-3);
  }
  .box {
    position: relative;
    flex: none;
    width: 16px;
    height: 16px;
    margin-top: 2.5px;
  }
  input {
    appearance: none;
    position: absolute;
    inset: 0;
    margin: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    cursor: inherit;
    transition: background-color var(--ease);
  }
  /* Extends the 16px box to a comfortable target. */
  input::after {
    content: "";
    position: absolute;
    inset: -6px;
  }
  input:hover:not(:disabled) {
    border-color: var(--text-3);
  }
  input:checked,
  input:indeterminate {
    background: var(--accent);
    border-color: var(--accent);
  }
  input:disabled {
    background: var(--surface-2);
    border-color: var(--border);
  }
  svg {
    position: absolute;
    inset: 2px;
    fill: none;
    stroke: var(--on-accent);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0;
    pointer-events: none;
  }
  input:checked + svg,
  input:indeterminate + svg {
    opacity: 1;
  }
  input:disabled + svg {
    stroke: var(--text-3);
  }
  .text {
    min-width: 0;
  }
  .help {
    display: block;
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
</style>
