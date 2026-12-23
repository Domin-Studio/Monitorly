<script lang="ts">
  import { clock } from "../lib/clock.svelte";
  import { date } from "../lib/format";

  interface Props {
    at: number;
    warn?: number;
  }
  let { at, warn = 14 }: Props = $props();
  const days = $derived(Math.floor((at - clock.now) / 86_400_000));
</script>

<span class={{ warn: days < warn }}>{days < 0 ? "Expired" : `${days} days`}, {date(at)}</span>

<style>
  .warn {
    color: var(--degraded-text);
    font-weight: 550;
  }
</style>
