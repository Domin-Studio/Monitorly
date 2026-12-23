<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { Icon } from "../ui";

  interface Props {
    label: string;
    /** Summary of what is set inside, visible while closed. */
    hint?: string;
    open?: boolean;
    children: Snippet;
  }
  let { label, hint, open = false, children }: Props = $props();
  let shown = $state(untrack(() => open));
</script>

<details bind:open={shown}>
  <summary>
    <Icon name="chevron-right" /><span class="label">{label}</span>{#if hint && !shown}<span
        class="hint truncate"
      >
        {hint}
      </span>{/if}
  </summary>
  {#if shown}<div class="stack body">{@render children()}</div>{/if}
</details>

<style>
  summary {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    font-weight: 550;
    cursor: pointer;
    list-style: none;
    border-radius: var(--radius-sm);
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary :global(svg) {
    color: var(--text-3);
    transition: transform var(--ease);
  }
  details[open] summary :global(svg) {
    transform: rotate(90deg);
  }
  .label {
    flex: none;
  }
  .hint {
    font-weight: 400;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .body {
    padding: var(--sp-2) 0 var(--sp-3) 22px;
  }
</style>
