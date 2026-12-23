<script lang="ts">
  import LineChart from "../../charts/LineChart.svelte";
  import { latency } from "../../lib/format";
  import { bucketOf, toChart } from "../../lib/series";
  import type { SeriesPoint } from "../../lib/types";

  interface Props {
    points: SeriesPoint[];
  }
  let { points }: Props = $props();
  const to = $derived(Math.max(Date.now(), points.at(-1)?.at ?? 0));
</script>

<LineChart
  label="Average response time of all monitors, last 24 hours"
  series={[{ name: "Average", points: toChart(points) }]}
  from={to - 86_400_000}
  {to}
  bucketMs={bucketOf(points)}
  format={latency}
  height={230}
/>
