<script lang="ts" module>
  export interface ChartSeries {
    name: string;
    color?: string;
    points: { at: number; value: number | null; min?: number | null; max?: number | null; note?: string }[];
  }
  export interface ChartRange {
    from: number;
    to: number | null;
    label: string;
    tone: "down" | "provider" | "maintenance";
  }
</script>

<script lang="ts">
  import { dateTime, fromLocalInput, shortDate, time, toLocalInput } from "../lib/format";
  import { Table } from "../ui";
  import { bandPath, linePath, niceTicks, segments, timeTicks } from "./scale";

  interface Props {
    /** Names the chart for assistive technology. */
    label: string;
    series: ChartSeries[];
    from: number;
    to: number;
    bucketMs: number;
    format: (value: number) => string;
    height?: number;
    /** Fixed top of the axis, e.g. 100 for percentages. */
    max?: number;
    area?: boolean;
    ranges?: ChartRange[];
    threshold?: { value: number; label: string };
    busy?: boolean;
    empty?: string;
  }
  let {
    label,
    series,
    from,
    to,
    bucketMs,
    format,
    height = 220,
    max,
    area = false,
    ranges = [],
    threshold,
    busy = false,
    empty = "No measurements in this period.",
  }: Props = $props();

  let width = $state(0);
  let active = $state<number>();
  let showTable = $state(false);

  const color = (i: number) => series[i].color ?? `var(--series-${i + 1})`;
  const values = $derived(
    series.flatMap((s) => s.points.flatMap((p) => [p.value, p.max].filter((v) => v != null))),
  );
  const hasData = $derived(values.length > 0);
  const ticks = $derived(
    niceTicks(max ?? Math.max(...values, threshold?.value ?? 0, 0.001) * 1.05, height < 160 ? 2 : 4),
  );
  const pad = $derived({
    top: 10,
    right: 12,
    bottom: 24,
    left: Math.max(44, ...ticks.map((t) => format(t).length * 6.4 + 12)),
  });
  const top = $derived(max ?? ticks[ticks.length - 1]);
  const plotW = $derived(Math.max(1, width - pad.left - pad.right));
  const plotH = $derived(height - pad.top - pad.bottom);
  const x = $derived((at: number) => pad.left + ((at - from) / Math.max(1, to - from)) * plotW);
  const y = $derived((v: number) => pad.top + plotH - (Math.min(v, top) / top) * plotH);
  const offset = (at: number) => {
    const minute = Math.floor(at / 60_000) * 60_000;
    return Date.parse(`${toLocalInput(minute)}:00Z`) - minute;
  };
  const xTicks = $derived(timeTicks(from, to, Math.max(2, Math.floor(plotW / 90)), offset));
  const midnight = (at: number) => fromLocalInput(`${toLocalInput(at).slice(0, 10)}T00:00`) === at;
  // Series share their buckets, so the longest one provides the positions to step through.
  const axis = $derived(
    series.reduce((a, b) => (b.points.length > a.points.length ? b : a), series[0])?.points ?? [],
  );
  const at = $derived(active === undefined ? undefined : axis[active]?.at);
  const readout = $derived(
    at === undefined
      ? []
      : series.map((s, i) => ({ name: s.name, color: color(i), point: s.points.find((p) => p.at === at) })),
  );
  const activeRanges = $derived(
    at === undefined ? [] : ranges.filter((r) => r.from <= at + bucketMs && (r.to ?? Infinity) >= at),
  );
  const spoken = $derived(
    at === undefined
      ? "Use the arrow keys to read values"
      : `${dateTime(at)}: ${readout.map((r) => `${r.name} ${r.point?.value == null ? "no data" : format(r.point.value)}`).join(", ")}${activeRanges.map((r) => `. ${r.label}`).join("")}`,
  );

  function nearest(clientX: number, box: DOMRect) {
    const target = from + ((clientX - box.left - pad.left) / plotW) * (to - from);
    let best = 0;
    for (let i = 1; i < axis.length; i++) {
      if (Math.abs(axis[i].at - target) < Math.abs(axis[best].at - target)) best = i;
    }
    active = axis.length ? best : undefined;
  }
  function key(event: KeyboardEvent) {
    const last = axis.length - 1;
    if (last < 0) return;
    const current = active ?? last;
    const next = {
      ArrowLeft: current - 1,
      ArrowRight: current + 1,
      PageUp: current - 10,
      PageDown: current + 10,
      Home: 0,
      End: last,
    }[event.key];
    if (event.key === "Escape") active = undefined;
    if (next === undefined) return;
    event.preventDefault();
    active = Math.max(0, Math.min(last, next));
  }
</script>

<figure class={{ busy }}>
  {#if series.length > 1}
    <ul class="legend">
      {#each series as s, i (s.name)}<li><i style:background={color(i)}></i>{s.name}</li>{/each}
    </ul>
  {/if}
  {#if showTable}
    <div class="table">
      <Table caption={label} dense>
        {#snippet head()}
          <tr>
            <th>Time</th>
            {#each series as s (s.name)}<th class="right">{s.name}</th>{/each}
            {#if series.some((s) => s.points.some((p) => p.note))}<th>Note</th>{/if}
          </tr>
        {/snippet}
        {#each [...axis].reverse() as row (row.at)}
          <tr>
            <td>{dateTime(row.at)}</td>
            {#each series as s (s.name)}
              {const point = $derived(s.points.find((p) => p.at === row.at))}
              <td class="right">{point?.value == null ? "–" : format(point.value)}</td>
            {/each}
            {#if series.some((s) => s.points.some((p) => p.note))}<td>{row.note ?? ""}</td>{/if}
          </tr>
        {/each}
      </Table>
    </div>
  {:else}
    <!-- A slider is the closest native pattern for stepping through values along one axis. -->
    <div
      class="plot"
      bind:clientWidth={width}
      style:height="{height}px"
      role="slider"
      tabindex={hasData ? 0 : -1}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={Math.max(0, axis.length - 1)}
      aria-valuenow={active ?? Math.max(0, axis.length - 1)}
      aria-valuetext={hasData ? spoken : empty}
      aria-disabled={!hasData}
      onkeydown={key}
      onpointermove={(event) => nearest(event.clientX, event.currentTarget.getBoundingClientRect())}
      onpointerdown={(event) => nearest(event.clientX, event.currentTarget.getBoundingClientRect())}
      onpointerleave={() => (active = undefined)}
      onblur={() => (active = undefined)}
    >
      {#if width > 0}
        <svg {width} {height} aria-hidden="true">
          {#each ticks as tick (tick)}
            <line class="grid" x1={pad.left} x2={width - pad.right} y1={y(tick)} y2={y(tick)} />
            {#if hasData}<text class="tick" x={pad.left - 8} y={y(tick)} dy="0.32em" text-anchor="end">
                {format(tick)}
              </text>{/if}
          {/each}
          {#each xTicks as tick (tick)}
            <text class="tick" x={x(tick)} y={height - 6} text-anchor="middle">
              {midnight(tick) ? shortDate(tick) : time(tick)}
            </text>
          {/each}
          {#each ranges as r, i (i)}
            {const start = $derived(Math.max(x(r.from), pad.left))}
            {const end = $derived(Math.min(x(r.to ?? to), width - pad.right))}
            {#if end > pad.left && start < width - pad.right}
              <rect
                class="range {r.tone}"
                x={start}
                y={pad.top}
                width={Math.max(2, end - start)}
                height={plotH}
              />
              {#if r.tone === "provider"}
                <rect
                  class="flag"
                  x={start}
                  y={pad.top - 6}
                  width={Math.max(6, end - start)}
                  height="4"
                  rx="2"
                />
              {/if}
            {/if}
          {/each}
          {#each series as s, i (s.name)}
            {#each segments(s.points, bucketMs) as run, r (r)}
              {const xy = $derived(run.map((p) => [x(p.at), y(p.value as number)] as [number, number]))}
              {#if run.some((p) => p.max != null)}
                <path
                  class="band"
                  style:fill={color(i)}
                  d={bandPath(
                    run.map((p, k) => ({
                      x: xy[k][0],
                      lo: y(p.min ?? (p.value as number)),
                      hi: y(p.max ?? (p.value as number)),
                    })),
                  )}
                />
              {:else if area && run.length > 1}
                <path
                  class="band"
                  style:fill={color(i)}
                  d="{linePath(xy)}L{xy[xy.length - 1][0]} {y(0)}L{xy[0][0]} {y(0)}Z"
                />
              {/if}
              {#if run.length === 1}
                <circle style:fill={color(i)} cx={xy[0][0]} cy={xy[0][1]} r="2" />
              {:else}
                <path class="line" style:stroke={color(i)} d={linePath(xy)} />
              {/if}
            {/each}
          {/each}
          {#if threshold && threshold.value <= top}
            <line
              class="threshold"
              x1={pad.left}
              x2={width - pad.right}
              y1={y(threshold.value)}
              y2={y(threshold.value)}
            />
            <text class="tick limit" x={width - pad.right} y={y(threshold.value) - 5} text-anchor="end">
              {threshold.label}
            </text>
          {/if}
          {#if at !== undefined}
            <line class="cross" x1={x(at)} x2={x(at)} y1={pad.top} y2={pad.top + plotH} />
            {#each readout as r (r.name)}
              {#if r.point?.value != null}
                <circle class="marker" style:fill={r.color} cx={x(at)} cy={y(r.point.value)} r="4" />
              {/if}
            {/each}
          {/if}
        </svg>
        {#if at !== undefined}
          <div class={["tip", x(at) > width / 2 && "left"]} style:left="{x(at)}px" aria-hidden="true">
            <div class="when">{dateTime(at)}</div>
            {#each readout as r (r.name)}
              <div class="value">
                <i style:background={r.color}></i>
                <strong>{r.point?.value == null ? "No data" : format(r.point.value)}</strong>
                <span>{r.name}</span>
              </div>
              {#if r.point?.min != null && r.point.max != null}
                <div class="when">{format(r.point.min)} to {format(r.point.max)}</div>
              {/if}
              {#if r.point?.note}<div class="note">{r.point.note}</div>{/if}
            {/each}
            {#each activeRanges as r, i (i)}<div class="note">{r.label}</div>{/each}
          </div>
        {/if}
      {/if}
      {#if !hasData}<p class="empty">{empty}</p>{/if}
    </div>
  {/if}
  {#if hasData}
    <button type="button" class="toggle" onclick={() => (showTable = !showTable)}>
      {showTable ? "Show chart" : "Show as table"}
    </button>
  {/if}
</figure>

<style>
  figure {
    position: relative;
    min-width: 0;
    transition: opacity var(--ease);
  }
  .busy {
    opacity: 0.55;
  }
  .plot {
    position: relative;
    width: 100%;
    touch-action: pan-y;
    border-radius: var(--radius-sm);
  }
  svg {
    display: block;
    overflow: visible;
  }
  .grid {
    stroke: var(--border);
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
  .tick {
    fill: var(--text-3);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .limit {
    fill: var(--text-2);
  }
  .line {
    fill: none;
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .band {
    opacity: 0.12;
  }
  .threshold {
    stroke: var(--text-2);
    stroke-width: 1.5;
    stroke-dasharray: 6 4;
  }
  .cross {
    stroke: var(--text-3);
    stroke-width: 1;
  }
  .marker {
    stroke: var(--surface);
    stroke-width: 2;
  }
  .range.down {
    fill: var(--down);
    opacity: 0.14;
  }
  .range.provider,
  .range.maintenance {
    fill: var(--maintenance);
    opacity: 0.12;
  }
  .flag {
    fill: var(--maintenance);
  }
  .tip {
    position: absolute;
    top: 6px;
    z-index: 2;
    margin-left: 12px;
    padding: 7px 10px;
    max-width: 260px;
    width: max-content;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .tip.left {
    margin-left: -12px;
    transform: translateX(-100%);
  }
  .when {
    color: var(--text-2);
    font-size: var(--fs-xs);
  }
  .value {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .value i {
    width: 10px;
    height: 2px;
    border-radius: 1px;
  }
  .value strong {
    font-weight: 620;
  }
  .value span {
    color: var(--text-2);
  }
  .note {
    margin-top: 3px;
    padding-top: 3px;
    border-top: 1px solid var(--border);
    color: var(--text-2);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    margin: 0 0 6px;
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .legend li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .legend i {
    width: 12px;
    height: 2px;
  }
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--text-2);
  }
  .toggle {
    padding: 4px 0;
    border: 0;
    background: none;
    font-size: var(--fs-sm);
    color: var(--text-2);
    cursor: pointer;
  }
  .toggle:hover {
    color: var(--text);
    text-decoration: underline;
  }
  .table {
    max-height: 320px;
    overflow-y: auto;
  }
</style>
