<script lang="ts">
  import type { Snippet } from "svelte";
  import { tooltip } from "./tooltip";
  import type { Placement } from "./position";

  interface Props {
    text: string;
    placement?: Placement;
    children: Snippet;
  }
  let { text, placement = "top", children }: Props = $props();
</script>

<!-- Focusable so that the explanation is reachable without a mouse. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<span class="tip" tabindex="0" {@attach tooltip(text, placement)}>
  {@render children()}{" "}<span class="sr-only">({text})</span>
</span>

<style>
  .tip {
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-sm);
  }
</style>
