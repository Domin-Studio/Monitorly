<script lang="ts">
  let { spans }: { spans: number[] } = $props();
  const cells = $derived.by(() => {
    let x = 0;
    return spans.map((span) => {
      const cell = { x: x + 0.75, width: (span / 12) * 36 - 1.5 };
      x += (span / 12) * 36;
      return cell;
    });
  });
</script>

<svg viewBox="0 0 36 20" width="36" height="20" aria-hidden="true">
  {#each cells as cell, i (i)}
    <rect x={cell.x} y="1" width={cell.width} height="18" rx="2" />
  {/each}
</svg>

<style>
  rect {
    fill: color-mix(in srgb, currentColor 18%, transparent);
    stroke: currentColor;
    stroke-width: 1;
  }
</style>
