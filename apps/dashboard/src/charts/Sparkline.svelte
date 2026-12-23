<script lang="ts">
  import { linePath } from "./scale";

  interface Props {
    values: (number | null)[];
    label: string;
    width?: number;
    height?: number;
  }
  let { values, label, width = 120, height = 28 }: Props = $props();
  const known = $derived(values.filter((v) => v !== null));
  const runs = $derived.by(() => {
    if (!known.length) return [];
    const min = Math.min(...known);
    const span = Math.max(...known) - min || 1;
    const out: [number, number][][] = [[]];
    values.forEach((v, i) => {
      if (v === null) out.push([]);
      else
        out[out.length - 1].push([
          2 + (i / Math.max(1, values.length - 1)) * (width - 4),
          height - 3 - ((v - min) / span) * (height - 6),
        ]);
    });
    return out.filter((r) => r.length);
  });
</script>

<svg viewBox="0 0 {width} {height}" {height} role="img" aria-label={label} preserveAspectRatio="none">
  {#each runs as run, i (i)}<path
      d={run.length > 1 ? linePath(run) : `M${run[0][0]} ${run[0][1]}h1`}
    />{/each}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
  }
  path {
    fill: none;
    stroke: var(--series-1);
    stroke-width: 1.5;
    stroke-linejoin: round;
    stroke-linecap: round;
    vector-effect: non-scaling-stroke;
  }
</style>
