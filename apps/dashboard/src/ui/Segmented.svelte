<script lang="ts" generics="T extends string | number | null">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  interface Props {
    value?: T;
    options: readonly { value: T; label: string; icon?: IconName; disabled?: boolean }[];
    /** Accessible name of the group. */
    label: string;
    size?: "sm" | "md";
    /** Show only icons; labels stay available to assistive technology. */
    iconOnly?: boolean;
    full?: boolean;
    disabled?: boolean;
    onchange?: (value: T) => void;
  }
  let {
    value = $bindable(),
    options,
    label,
    size = "md",
    iconOnly = false,
    full = false,
    disabled = false,
    onchange,
  }: Props = $props();
  const name = $props.id();
</script>

<div class={["segmented", size, full && "full"]} role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <label title={iconOnly ? option.label : undefined}>
      <input
        type="radio"
        {name}
        value={option.value}
        disabled={disabled || option.disabled}
        bind:group={value}
        onchange={() => onchange?.(option.value)}
      />
      {#if option.icon}<Icon name={option.icon} />{/if}
      <span class={{ "sr-only": iconOnly && option.icon }}>{option.label}</span>
    </label>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: var(--radius);
    background: var(--surface-2);
    border: 1px solid var(--border);
    max-width: 100%;
    align-self: flex-start;
    justify-self: start;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .full {
    display: flex;
    align-self: stretch;
    justify-self: stretch;
  }
  .full label {
    flex: 1;
  }
  label {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: calc(var(--control-h) - 6px);
    padding: 0 10px;
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text-2);
    white-space: nowrap;
    cursor: pointer;
    transition: color var(--ease);
  }
  .sm label {
    height: 22px;
    padding: 0 8px;
  }
  label:hover {
    color: var(--text);
  }
  label:has(:checked) {
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 1px 2px rgb(19 23 34 / 0.14);
  }
  :global([data-theme="dark"]) label:has(:checked) {
    background: var(--border-strong);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  label:has(:disabled) {
    color: var(--text-3);
    cursor: not-allowed;
  }
  input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  @media (pointer: coarse) {
    label,
    .sm label {
      height: 34px;
    }
  }
</style>
