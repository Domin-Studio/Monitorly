<script lang="ts">
  import { niceTicks } from "./scale";

  interface Props {
    label: string;
    items: { label: string; value: number }[];
    format: (value: number) => string;
    height?: number;
    color?: string;
  }
  let { label, items, format, height = 140, color = "var(--series-1)" }: Props = $props();
  let width = $state(0);
  let active = $state<number>();
  const left = 32;
  const bottom = 22;
  const ticks = $derived(niceTicks(Math.max(1, ...items.map((i) => i.value)), 2).filter(Number.isInteger));
  const top = $derived(ticks[ticks.length - 1]);
  const slot = $derived((width - left) / Math.max(1, items.length));
  const bar = $derived(Math.max(1, Math.min(24, slot - 2)));
  const plotH = $derived(height - bottom - 6);
  const y = $derived((v: number) => 6 + plotH - (v / top) * plotH);
  const every = $derived(Math.max(1, Math.ceil(76 / slot)));

  function key(event: KeyboardEvent) {
    const last = items.length - 1;
    const current = active ?? last;
    const next = { ArrowLeft: current - 1, ArrowRight: current + 1, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    active = Math.max(0, Math.min(last, next));
  }
</script>

<div
  class="plot"
  bind:clientWidth={width}
  style:height="{height}px"
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={Math.max(0, items.length - 1)}
  aria-valuenow={active ?? Math.max(0, items.length - 1)}
  aria-valuetext={active === undefined
    ? "Use the arrow keys to read values"
    : `${items[active].label}: ${format(items[active].value)}`}
  onkeydown={key}
  onblur={() => (active = undefined)}
  onpointerleave={() => (active = undefined)}
>
  {#if width}
    <svg {width} {height} aria-hidden="true">
      {#each ticks as tick (tick)}
        <line x1={left} x2={width} y1={y(tick)} y2={y(tick)} />
        <text x={left - 8} y={y(tick)} dy="0.32em" text-anchor="end">{tick}</text>
      {/each}
      {#each items as item, i (i)}
        {const x = $derived(left + i * slot + (slot - bar) / 2)}
        {const h = $derived((item.value / top) * plotH)}
        {const r = $derived(Math.min(4, bar / 2, h))}
        {#if item.value > 0}
          <path
            class={{ dim: active !== undefined && active !== i }}
            style:fill={color}
            d="M{x} {y(0)}v{-(h - r)}q0 {-r} {r} {-r}h{bar - 2 * r}q{r} 0 {r} {r}v{h - r}z"
          />
        {/if}
        <rect
          role="presentation"
          x={left + i * slot}
          y="0"
          width={slot}
          height={height - bottom}
          fill="transparent"
          onpointerenter={() => (active = i)}
        />
        {#if i % every === Math.floor(every / 2) && left + i * slot + 36 < width}
          <text x={left + i * slot + slot / 2} y={height - 5} text-anchor="middle">
            {item.label}
          </text>
        {/if}
      {/each}
    </svg>
    {#if active !== undefined}
      <div
        class={["tip", active > items.length / 2 && "left"]}
        style:left="{left + (active + 0.5) * slot}px"
        aria-hidden="true"
      >
        <strong>{format(items[active].value)}</strong>
        <span>{items[active].label}</span>
      </div>
    {/if}
  {/if}
</div>

<style>
  .plot {
    position: relative;
    width: 100%;
    border-radius: var(--radius-sm);
  }
  svg {
    display: block;
  }
  line {
    stroke: var(--border);
    shape-rendering: crispEdges;
  }
  text {
    fill: var(--text-3);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .dim {
    opacity: 0.45;
  }
  .tip {
    position: absolute;
    top: 0;
    margin-left: 14px;
    padding: 5px 9px;
    display: flex;
    gap: 6px;
    white-space: nowrap;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    font-size: var(--fs-sm);
    pointer-events: none;
  }
  .tip.left {
    margin-left: -14px;
    transform: translateX(-100%);
  }
  .tip span {
    color: var(--text-2);
  }
</style>
