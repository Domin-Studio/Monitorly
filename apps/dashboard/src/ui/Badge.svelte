<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    tone?: "neutral" | "accent" | "up" | "degraded" | "down" | "maintenance";
    children: Snippet;
  }
  let { tone = "neutral", children }: Props = $props();
</script>

<span class="badge {tone}">{@render children()}</span>

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: var(--fs-xs);
    font-weight: 550;
    white-space: nowrap;
  }
  .accent {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .up {
    background: var(--up-soft);
    color: var(--up-text);
  }
  .degraded {
    background: var(--degraded-soft);
    color: var(--degraded-text);
  }
  .down {
    background: var(--down-soft);
    color: var(--down-text);
  }
  .maintenance {
    background: var(--maintenance-soft);
    color: var(--text-2);
  }
</style>
