<script lang="ts">
  import { look } from "../lib/colours";
  import type { Theme } from "../editor/model/types";

  interface Props {
    theme: Theme;
    dark?: boolean;
    /** A small picture for lists. */
    compact?: boolean;
  }
  let { theme, dark = false, compact = false }: Props = $props();
  const style = $derived(
    Object.entries(look(theme)[dark ? "dark" : "light"])
      .map(([name, value]) => `${name}:${value}`)
      .join(";"),
  );
</script>

<div class={["preview", { compact }]} {style} aria-hidden="true">
  <div class="side">
    <b></b><i class="on"></i><i></i><i></i>
  </div>
  <div class="main">
    <div class="head">
      <strong>Overview</strong>
      <span class="button">New</span>
    </div>
    <div class="card">
      <p><span class="dot up"></span>Shop<em>Up</em></p>
      <p><span class="dot degraded"></span>Search<em>Slow</em></p>
      <p><span class="dot down"></span>Mail<em class="bad">Down</em></p>
    </div>
    {#if !compact}<p class="note">Checked a minute ago. <span class="link">Details</span></p>{/if}
  </div>
</div>

<style>
  .preview {
    display: grid;
    grid-template-columns: 72px 1fr;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    font-family: var(--font);
    font-size: var(--fs-sm);
    overflow: hidden;
  }
  .compact {
    grid-template-columns: 36px 1fr;
    border: 0;
    border-radius: 0;
    font-size: 11px;
  }
  .side {
    display: grid;
    align-content: start;
    gap: 8px;
    padding: 12px 10px;
    border-right: 1px solid var(--border);
    background: var(--bg);
  }
  .compact .side {
    gap: 6px;
    padding: 10px 6px;
  }
  .side b,
  .side i {
    height: 7px;
    border-radius: 3px;
    background: var(--border-strong);
  }
  .side b {
    width: 60%;
    background: var(--accent);
  }
  .side i.on {
    background: var(--text-3);
  }
  .main {
    display: grid;
    gap: 10px;
    padding: 12px;
  }
  .compact .main {
    gap: 6px;
    padding: 8px;
  }
  .head,
  .card p {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .head {
    justify-content: space-between;
    font-family: var(--font-heading);
  }
  .button {
    padding: 2px 9px;
    border-radius: var(--radius-sm);
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 600;
  }
  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .card p {
    padding: 6px 10px;
  }
  .compact .card p {
    padding: 2px 7px;
  }
  .card p + p {
    border-top: 1px solid var(--border);
  }
  em {
    margin-left: auto;
    color: var(--text-3);
    font-style: normal;
  }
  em.bad {
    padding: 0 6px;
    border-radius: var(--radius-sm);
    background: var(--down-soft);
    color: var(--down-text);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .dot.up {
    background: var(--up);
  }
  .dot.degraded {
    background: var(--degraded);
  }
  .dot.down {
    background: var(--down);
  }
  .note {
    color: var(--text-2);
  }
  .link {
    color: var(--accent-text);
    text-decoration: underline;
  }
</style>
