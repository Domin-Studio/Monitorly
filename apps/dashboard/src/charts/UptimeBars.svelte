<script lang="ts">
  import { duration, percent } from "../lib/format";
  import { uptimeLevel } from "./scale";

  interface Props {
    /** Oldest first. */
    bars: { label: string; pct: number | null; downtimeMs?: number }[];
    /** Names the strip, e.g. "Uptime of API gateway in the last 24 hours". */
    label: string;
    height?: number;
    /** Rows in tables are read as one value; the detail page allows stepping through days. */
    interactive?: boolean;
  }
  let { bars, label, height = 24, interactive = false }: Props = $props();
  let active = $state<number>();
  let width = $state(0);

  const describe = (bar: (typeof bars)[number]) =>
    bar.pct === null
      ? "No data"
      : `${percent(bar.pct)}${bar.downtimeMs ? `, down for ${duration(bar.downtimeMs)}` : ""}`;
  const known = $derived(bars.filter((b) => b.pct !== null));
  const average = $derived(
    known.length ? known.reduce((sum, b) => sum + (b.pct as number), 0) / known.length : null,
  );
  const summary = $derived(
    `${label}: ${average === null ? "no data" : `${percent(average)} on average, ${known.filter((b) => (b.pct as number) < 100).length} of ${bars.length} periods with problems`}`,
  );

  function key(event: KeyboardEvent) {
    const last = bars.length - 1;
    const current = active ?? last;
    const next = { ArrowLeft: current - 1, ArrowRight: current + 1, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    active = Math.max(0, Math.min(last, next));
  }
</script>

{#snippet strip()}
  {#each bars as bar, i (i)}
    <span
      class={["bar", uptimeLevel(bar.pct), active === i && "active"]}
      role="presentation"
      onpointerenter={() => (active = i)}
    ></span>
  {/each}
{/snippet}

<div class="wrap" bind:clientWidth={width} onpointerleave={() => (active = undefined)} role="presentation">
  {#if interactive}
    <div
      class="strip"
      style:height="{height}px"
      role="slider"
      tabindex="0"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={Math.max(0, bars.length - 1)}
      aria-valuenow={active ?? Math.max(0, bars.length - 1)}
      aria-valuetext={active === undefined ? summary : `${bars[active].label}: ${describe(bars[active])}`}
      onkeydown={key}
      onblur={() => (active = undefined)}
    >
      {@render strip()}
    </div>
  {:else}
    <div class="strip" style:height="{height}px" role="img" aria-label={summary}>{@render strip()}</div>
  {/if}
  {#if active !== undefined && bars[active]}
    <div
      class={["tip", active > bars.length / 2 && "left"]}
      style:left="{((active + 0.5) / bars.length) * width}px"
      aria-hidden="true"
    >
      <strong>{describe(bars[active])}</strong><span>{bars[active].label}</span>
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    min-width: 0;
    /* Keeps hover working above row links. */
    z-index: 1;
  }
  .strip {
    display: flex;
    align-items: flex-end;
    border-radius: var(--radius-sm);
  }
  /* The transparent border is the gap between bars and belongs to the hover target. */
  .bar {
    flex: 1;
    min-width: 0;
    height: 100%;
    border-inline: 1px solid transparent;
    background-clip: padding-box;
    background-color: var(--up);
    border-radius: 2px;
  }
  /* Bars with problems are taller, so they stand out without relying on colour. */
  .up,
  .none {
    height: 72%;
  }
  .none {
    background-color: var(--border);
  }
  .partial {
    background-color: var(--degraded);
  }
  .down {
    background-color: var(--down);
  }
  .active {
    opacity: 0.65;
  }
  .tip {
    position: absolute;
    bottom: calc(100% + 4px);
    z-index: 5;
    display: grid;
    padding: 5px 9px;
    white-space: nowrap;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    font-size: var(--fs-sm);
    line-height: 1.35;
    pointer-events: none;
    transform: translateX(-12px);
  }
  .tip.left {
    transform: translateX(calc(-100% + 12px));
  }
  .tip strong {
    font-weight: 600;
  }
  .tip span {
    color: var(--text-2);
  }
</style>
