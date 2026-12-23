<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  type Props = {
    variant?: "primary" | "secondary" | "ghost" | "danger";
    size?: "sm" | "md";
    icon?: IconName;
    iconEnd?: IconName;
    loading?: boolean;
    /** Renders an anchor instead of a button. */
    href?: string;
    full?: boolean;
    children?: Snippet;
  } & Omit<HTMLButtonAttributes, "size"> &
    Pick<HTMLAnchorAttributes, "target" | "rel" | "download">;

  let {
    variant = "secondary",
    size = "md",
    icon,
    iconEnd,
    loading = false,
    href,
    full = false,
    children,
    disabled,
    type = "button",
    class: className = "",
    ...rest
  }: Props = $props();
  const classes = $derived(["btn", variant, size, full && "full", loading && "loading", className]);
</script>

{#snippet content()}
  {#if icon}<Icon name={icon} />{/if}
  {#if children}<span class="label">{@render children()}</span>{/if}
  {#if iconEnd}<Icon name={iconEnd} />{/if}
  {#if loading}<span class="spinner" aria-hidden="true"></span>{/if}
{/snippet}

{#if href && !disabled}
  <a {href} class={classes} {...rest as HTMLAnchorAttributes}>{@render content()}</a>
{:else}
  <button {type} class={classes} disabled={disabled || loading} aria-busy={loading || undefined} {...rest}>
    {@render content()}
  </button>
{/if}

<style>
  .btn {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: var(--control-h);
    padding: 0 12px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    font-size: var(--fs-md);
    font-weight: 550;
    line-height: 1;
    white-space: nowrap;
    text-decoration: none;
    cursor: pointer;
    user-select: none;
    transition:
      background-color var(--ease),
      border-color var(--ease),
      color var(--ease);
  }
  .sm {
    height: 28px;
    padding: 0 9px;
    font-size: var(--fs-sm);
  }
  .full {
    width: 100%;
  }
  .label {
    padding: 1px 0;
  }
  .primary {
    background: var(--accent);
    color: var(--on-accent);
  }
  .primary:hover {
    background: var(--accent-hover);
  }
  .secondary {
    background: var(--surface);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .secondary:hover {
    background: var(--surface-2);
  }
  .ghost {
    background: transparent;
    color: var(--text-2);
  }
  .ghost:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .danger {
    background: var(--surface);
    border-color: color-mix(in srgb, var(--down) 45%, var(--border));
    color: var(--down);
  }
  .danger:hover {
    background: var(--down-soft);
  }
  .btn:active {
    filter: brightness(0.96);
  }
  .btn:disabled {
    cursor: not-allowed;
  }
  .btn:disabled:not(.loading) {
    background: var(--surface-2);
    border-color: var(--border);
    color: var(--text-3);
  }
  .ghost:disabled:not(.loading) {
    background: transparent;
    border-color: transparent;
  }
  .loading > :global(:not(.spinner)) {
    visibility: hidden;
  }
  .spinner {
    position: absolute;
    width: 14px;
    height: 14px;
    border: 2px solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 700ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
  @media (pointer: coarse) {
    .btn {
      min-height: 40px;
    }
  }
</style>
