<script lang="ts">
  import Sparkline from "../charts/Sparkline.svelte";
  import type { Tone, View, ViewNode } from "../lib/types";
  import { Badge, StatusDot, Table } from "../ui";

  interface Props {
    view: View | null | undefined;
  }
  let { view }: Props = $props();
  // Only web links: plugin output is untrusted.
  const safe = (url?: string | null) => (url && /^https?:\/\//i.test(url) ? url : undefined);
</script>

{#snippet label(text: string, tone: Tone | undefined, url: string | null | undefined)}
  {#if tone && tone !== "neutral"}<StatusDot status={tone} />{/if}
  {#if safe(url)}<a href={safe(url)} target="_blank" rel="noopener noreferrer">{text}</a>{:else}{text}{/if}
{/snippet}

{#snippet node(item: ViewNode)}
  {#if item.type === "stat"}
    <div>
      <div class="muted small">{item.label}</div>
      <div class="value">
        {#if item.tone && item.tone !== "neutral"}<StatusDot status={item.tone} />{/if}
        {item.value}{#if item.unit}<span class="unit">{item.unit}</span>{/if}
      </div>
      {#if item.detail}<div class="faint small">{item.detail}</div>{/if}
    </div>
  {:else if item.type === "text"}
    <p>{@render label(item.text, item.tone, item.url)}</p>
  {:else if item.type === "table"}
    <Table caption="Plugin data" dense>
      {#snippet head()}<tr>
          {#each item.columns as column, i (i)}<th>{column}</th>{/each}
        </tr>{/snippet}
      {#each item.rows as row, i (i)}
        <tr>
          {#each row as cell, k (k)}<td>{@render label(cell.text, cell.tone, cell.url)}</td>{/each}
        </tr>
      {/each}
    </Table>
  {:else if item.type === "list"}
    <ul>
      {#each item.items as entry, i (i)}
        <li>
          <span>{@render label(entry.text, entry.tone, entry.url)}</span>
          {#if entry.detail}<span class="muted small">{entry.detail}</span>{/if}
        </li>
      {/each}
    </ul>
  {:else if item.type === "progress"}
    <div>
      <div class="between small">
        <span>{item.label}</span><span class="num">{item.detail ?? `${Math.round(item.value)}%`}</span>
      </div>
      <progress class={item.tone} max="100" value={item.value} aria-label={item.label}></progress>
    </div>
  {:else if item.type === "sparkline"}
    {const last = $derived(item.points.findLast((p) => p !== null))}
    <div>
      <div class="between small">
        <span class="muted">{item.label}</span><span class="num">
          {last ?? "–"}{item.unit ? ` ${item.unit}` : ""}
        </span>
      </div>
      <Sparkline values={item.points} label="{item.label}, latest value {last ?? 'unknown'}" />
    </div>
  {:else if item.type === "badge"}
    <div><Badge tone={item.tone}>{item.text}</Badge></div>
  {:else if item.type === "group"}
    <div>
      {#if item.title}<h3>{item.title}</h3>{/if}
      <div class={["group", item.direction]}>
        {#each item.children as child, i (i)}{@render node(child)}{/each}
      </div>
    </div>
  {/if}
{/snippet}

{#if view?.nodes?.length}
  <div class="group">
    {#each view.nodes as item, i (i)}{@render node(item)}{/each}
  </div>
{:else}
  <p class="muted">The plugin has nothing to show.</p>
{/if}

<style>
  .group {
    display: grid;
    gap: var(--sp-3);
    min-width: 0;
  }
  .group.row {
    grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
  }
  .value {
    display: flex;
    align-items: baseline;
    gap: 6px;
    font-size: var(--fs-xl);
    font-weight: 600;
  }
  .unit {
    font-size: var(--fs-sm);
    font-weight: 400;
    color: var(--text-2);
  }
  .between {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-2);
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-3);
    padding: 5px 0;
    border-bottom: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: 0;
  }
  p,
  li {
    overflow-wrap: anywhere;
  }
  h3 {
    margin-bottom: var(--sp-2);
  }
  progress {
    appearance: none;
    display: block;
    width: 100%;
    height: 6px;
    margin-top: 5px;
    border: 0;
    border-radius: 3px;
    overflow: hidden;
    background: var(--surface-2);
  }
  progress::-webkit-progress-bar {
    background: var(--surface-2);
  }
  progress::-webkit-progress-value {
    background: var(--c, var(--accent));
  }
  progress::-moz-progress-bar {
    background: var(--c, var(--accent));
  }
  progress.up {
    --c: var(--up);
  }
  progress.degraded {
    --c: var(--degraded);
  }
  progress.down {
    --c: var(--down);
  }
  progress.maintenance {
    --c: var(--maintenance);
  }
</style>
