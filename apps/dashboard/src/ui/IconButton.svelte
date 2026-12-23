<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { tooltip } from "./tooltip";

  type Props = {
    icon: IconName;
    /** Accessible name, also shown as the tooltip. */
    label: string;
    size?: "sm" | "md";
    variant?: "ghost" | "secondary";
    pressed?: boolean;
    danger?: boolean;
    href?: string;
  } & HTMLButtonAttributes;

  let {
    icon,
    label,
    size = "md",
    variant = "ghost",
    pressed,
    danger = false,
    href,
    type = "button",
    class: className = "",
    ...rest
  }: Props = $props();
  const classes = $derived(["icon-btn", size, variant, danger && "danger", className]);
</script>

{#if href}
  <a {href} class={classes} aria-label={label} {@attach tooltip(label)}><Icon name={icon} /></a>
{:else}
  <button {type} class={classes} aria-label={label} aria-pressed={pressed} {@attach tooltip(label)} {...rest}>
    <Icon name={icon} />
  </button>
{/if}

<style>
  .icon-btn {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: var(--control-h);
    height: var(--control-h);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
    transition:
      background-color var(--ease),
      color var(--ease);
  }
  .sm {
    width: 28px;
    height: 28px;
  }
  .secondary {
    background: var(--surface);
    border-color: var(--border-strong);
  }
  .icon-btn:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }
  .icon-btn[aria-pressed="true"] {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .danger:hover:not(:disabled) {
    background: var(--down-soft);
    color: var(--down);
  }
  .icon-btn:disabled {
    color: var(--text-3);
    opacity: 0.55;
    cursor: not-allowed;
  }
  @media (pointer: coarse) {
    .icon-btn {
      min-width: 40px;
      min-height: 40px;
    }
  }
</style>
