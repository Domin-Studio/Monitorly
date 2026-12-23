<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    tone?: "info" | "success" | "warning" | "danger";
    title?: string;
    children?: Snippet;
    action?: Snippet;
  }
  let { tone = "info", title, children, action }: Props = $props();
  const icon = $derived(
    ({ info: "info", success: "success", warning: "incident", danger: "error" } as const)[tone],
  );
</script>

<div class="callout {tone}" role={tone === "danger" ? "alert" : "note"}>
  <Icon name={icon} />
  <div class="grow">
    {#if title}<p class="title">{title}</p>{/if}
    {#if children}<div class="text">{@render children()}</div>{/if}
  </div>
  {@render action?.()}
</div>

<style>
  .callout {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 10px 12px;
    border-radius: var(--radius);
    background: var(--surface-2);
    font-size: var(--fs-sm);
  }
  .callout > :global(svg) {
    margin-top: 2px;
    color: var(--text-2);
  }
  .success {
    background: var(--up-soft);
  }
  .success > :global(svg) {
    color: var(--up);
  }
  .warning {
    background: var(--degraded-soft);
  }
  .warning > :global(svg) {
    color: var(--degraded);
  }
  .danger {
    background: var(--down-soft);
  }
  .danger > :global(svg) {
    color: var(--down);
  }
  .title {
    font-weight: 600;
  }
  .text {
    overflow-wrap: anywhere;
    max-width: 80ch;
  }
</style>
