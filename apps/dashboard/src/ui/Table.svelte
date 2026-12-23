<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    /** Describes the table to screen readers. */
    caption: string;
    /** `<tr>` with `<th>` cells; use SortHeader for sortable columns. */
    head: Snippet;
    children: Snippet;
    dense?: boolean;
    /** Greys out the previous rows while a refetch is running. */
    busy?: boolean;
  }
  let { caption, head, children, dense = false, busy = false }: Props = $props();

  /** A table that scrolls sideways has to be reachable with the keyboard; others stay out of the tab order. */
  function scrollable(element: HTMLElement) {
    const observer = new ResizeObserver(() => {
      if (element.scrollWidth > element.clientWidth) element.tabIndex = 0;
      else element.removeAttribute("tabindex");
    });
    observer.observe(element);
    if (element.firstElementChild) observer.observe(element.firstElementChild);
    return () => observer.disconnect();
  }
</script>

<!--
  Cell helpers: `right` (numbers), `min` (shrink to content), `wide` / `md` / `lg` (hidden below 560, 760 and
  1100 px),
  `narrow` (only shown where `wide` is hidden, to repeat such a value inside another cell),
  `actions` (row buttons). Put `clickable` on rows whose first link should cover the whole row.
-->
<div class="scroll" {@attach scrollable}>
  <table class={["ui-table", dense && "dense", busy && "busy"]} aria-busy={busy || undefined}>
    <caption class="sr-only">{caption}</caption>
    <thead>{@render head()}</thead>
    <tbody>{@render children()}</tbody>
  </table>
</div>

<style>
  .scroll {
    overflow-x: auto;
    position: relative;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
    transition: opacity var(--ease);
  }
  .busy {
    opacity: 0.55;
  }
  .ui-table :global(th) {
    height: 34px;
    padding: 0 12px;
    text-align: left;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text-2);
    white-space: nowrap;
    border-bottom: 1px solid var(--border);
  }
  .ui-table :global(td) {
    height: 44px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  .dense :global(td) {
    height: 34px;
    padding: 4px 12px;
    font-size: var(--fs-sm);
  }
  .ui-table :global(:is(th, td):first-child) {
    padding-left: 0;
  }
  .ui-table :global(:is(th, td):last-child) {
    padding-right: 0;
  }
  .ui-table :global(tbody tr:last-child td) {
    border-bottom: 0;
  }
  .ui-table :global(:is(th, td).right) {
    text-align: right;
    white-space: nowrap;
  }
  .ui-table :global(.narrow) {
    display: none;
  }
  .ui-table :global(.min) {
    width: 1%;
    white-space: nowrap;
  }
  .ui-table :global(td.actions > *) {
    vertical-align: middle;
  }
  .ui-table :global(td.actions) {
    width: 1%;
    white-space: nowrap;
    text-align: right;
    position: relative;
    z-index: 1;
  }
  .ui-table :global(tr.clickable) {
    position: relative;
  }
  .ui-table :global(tr.clickable .cover::after) {
    content: "";
    position: absolute;
    inset: 0;
  }
  .ui-table :global(tr.clickable:hover) {
    background: var(--bg);
  }
  @media (max-width: 1100px) {
    .ui-table :global(:is(th, td).lg) {
      display: none;
    }
  }
  @media (max-width: 760px) {
    .ui-table :global(:is(th, td).md) {
      display: none;
    }
  }
  @media (max-width: 560px) {
    .ui-table :global(:is(th, td).wide) {
      display: none;
    }
    .ui-table :global(.wide:first-child + *) {
      padding-left: 0;
    }
    .ui-table :global(.narrow) {
      display: block;
    }
  }
</style>
