<script lang="ts">
  import { clock } from "../lib/clock.svelte";
  import { fullDateTime, relative } from "../lib/format";
  import { tooltip } from "../ui";

  interface Props {
    at: number | null | undefined;
    never?: string;
  }
  let { at, never = "Never" }: Props = $props();
</script>

{#if at}
  <time datetime={new Date(at).toISOString()} {@attach tooltip(fullDateTime(at))}>
    {relative(at, Math.max(clock.now, at > Date.now() ? 0 : at))}
  </time>
{:else}
  <span class="faint">{never}</span>
{/if}

<style>
  time {
    white-space: nowrap;
    position: relative;
  }
</style>
