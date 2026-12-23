<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  type Props = {
    checked?: boolean;
    label: string;
    help?: string;
    hideLabel?: boolean;
    onchange?: (checked: boolean) => void;
  } & Omit<HTMLInputAttributes, "checked" | "onchange" | "type">;

  let {
    checked = $bindable(false),
    label,
    help,
    hideLabel = false,
    onchange,
    disabled,
    ...rest
  }: Props = $props();
</script>

<label class={["switch", disabled && "disabled", hideLabel && "bare"]}>
  <span class={["text", hideLabel && "sr-only"]}>
    <span class="label">{label}</span>
    {#if help}<span class="help">{help}</span>{/if}
  </span>
  <input
    type="checkbox"
    role="switch"
    {disabled}
    {...rest}
    bind:checked
    onchange={() => onchange?.(checked)}
  />
</label>

<style>
  .switch {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: var(--sp-4);
    cursor: pointer;
  }
  .bare {
    vertical-align: middle;
    display: inline-flex;
    position: relative;
  }
  .disabled {
    cursor: not-allowed;
  }
  .label {
    font-weight: 500;
  }
  .help {
    display: block;
    font-size: var(--fs-sm);
    color: var(--text-2);
    max-width: 62ch;
  }
  input {
    appearance: none;
    position: relative;
    flex: none;
    width: 32px;
    height: 18px;
    margin: 1.5px 0;
    border-radius: 9px;
    background: var(--text-3);
    cursor: inherit;
    transition: background-color var(--ease);
  }
  input::before {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--surface);
    transition: transform var(--ease);
  }
  input::after {
    content: "";
    position: absolute;
    inset: -7px -4px;
  }
  input:checked {
    background: var(--accent);
  }
  input:checked::before {
    transform: translateX(14px);
  }
  input:disabled {
    opacity: 0.5;
  }
</style>
