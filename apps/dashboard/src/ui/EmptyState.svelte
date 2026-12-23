<script lang="ts">
  import type { Snippet } from "svelte";

  // Copied from assets/branding/illustrations; they use the theme's variables, so they must be inline.
  const files = import.meta.glob<string>("./art/*.svg", { query: "?raw", import: "default", eager: true });

  interface Props {
    title: string;
    /** What belongs here and why it is useful. */
    text?: string;
    compact?: boolean;
    /** Illustration in ./art, for pages that are empty as a whole. */
    art?: string;
    children?: Snippet;
  }
  let { title, text, compact = false, art, children }: Props = $props();
</script>

<div class={["empty", compact && "compact"]}>
  {#if art}<div class="art" aria-hidden="true">{@html files[`./art/${art}.svg`]}</div>{/if}
  <p class="title">{title}</p>
  {#if text}<p class="text">{text}</p>{/if}
  {#if children}<div class="actions">{@render children()}</div>{/if}
</div>

<style>
  .empty {
    display: grid;
    gap: 6px;
    justify-items: start;
    padding: var(--sp-6) 0;
  }
  .art {
    width: 200px;
    margin: 0 0 var(--sp-3) -8px;
  }
  .compact {
    padding: var(--sp-3) 0;
  }
  .title {
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .compact .title {
    font-size: var(--fs-md);
  }
  .text {
    color: var(--text-2);
    max-width: 62ch;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    margin-top: var(--sp-3);
  }
</style>
