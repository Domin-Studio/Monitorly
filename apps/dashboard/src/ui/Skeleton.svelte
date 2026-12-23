<script lang="ts">
  interface Props {
    /** Number of rows. */
    rows?: number;
    height?: number;
    width?: string;
    gap?: number;
  }
  let { rows = 1, height = 16, width = "100%", gap = 12 }: Props = $props();
</script>

<div class="skeleton" style:gap="{gap}px" aria-busy="true">
  <span class="sr-only">Loading</span>
  {#each { length: rows }, i (i)}
    <div class="bar" style:height="{height}px" style:width={rows > 1 && i === rows - 1 ? "60%" : width}></div>
  {/each}
</div>

<style>
  .skeleton {
    display: grid;
  }
  .bar {
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      background: var(--surface-hover);
    }
  }
</style>
