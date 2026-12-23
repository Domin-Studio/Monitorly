<script lang="ts">
  import { percent } from "../../lib/format";

  interface Props {
    value: number;
  }
  let { value }: Props = $props();
</script>

<span class="load">
  <span class="num">{percent(value, 0)}</span><span class="track">
    <span class={{ high: value >= 90 }} style:width="{Math.min(100, value)}%"></span>
  </span>
</span>

<style>
  .load {
    display: inline-grid;
    grid-template-columns: 40px 72px;
    align-items: center;
    gap: 8px;
  }
  .num {
    text-align: right;
  }
  .track {
    height: 5px;
    border-radius: 3px;
    background: var(--border);
    overflow: hidden;
  }
  .track span {
    display: block;
    height: 100%;
    background: var(--text-3);
  }
  .track .high {
    background: var(--degraded);
  }
</style>
