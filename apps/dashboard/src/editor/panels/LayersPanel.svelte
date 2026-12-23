<script lang="ts">
  import { onMount, tick } from "svelte";
  import { Button, EmptyState, Icon, IconButton } from "../../ui";
  import { useDrag } from "../dnd.svelte";
  import { BLOCKS, blockLabel, sectionLabel } from "../model/catalog";
  import { treeDrop, type TreeRow } from "../model/geometry";
  import type { Device } from "../model/types";
  import { DEVICE_NAME, useEditor } from "../store.svelte";

  const store = useEditor();
  const drag = useDrag();

  let tree = $state<HTMLElement>();
  let collapsed = $state<string[]>([]);
  let renaming = $state<string | null>(null);
  let focusId = $state<string | null>(null);

  interface Row {
    kind: "section" | "column" | "block";
    id: string;
    label: string;
    level: number;
    sectionIndex: number;
    columnId: string;
    index: number;
    parent: string | null;
    hidden: Device[];
    position: number;
    siblings: number;
  }

  const rows = $derived.by(() => {
    const out: Row[] = [];
    for (const [s, section] of store.layout.sections.entries()) {
      out.push({
        kind: "section",
        id: section.id,
        label: sectionLabel(section, s),
        level: 1,
        sectionIndex: s,
        columnId: section.columns[0]!.id,
        index: 0,
        parent: null,
        hidden: section.style.hide_on,
        position: s + 1,
        siblings: store.layout.sections.length,
      });
      if (collapsed.includes(section.id)) continue;
      const split = section.columns.length > 1;
      for (const [c, column] of section.columns.entries()) {
        if (split)
          out.push({
            kind: "column",
            id: column.id,
            label: `Column ${c + 1}`,
            level: 2,
            sectionIndex: s,
            columnId: column.id,
            index: 0,
            parent: section.id,
            hidden: [],
            position: c + 1,
            siblings: section.columns.length,
          });
        for (const [b, block] of column.blocks.entries())
          out.push({
            kind: "block",
            id: block.id,
            label: blockLabel(block),
            level: split ? 3 : 2,
            sectionIndex: s,
            columnId: column.id,
            index: b,
            parent: split ? column.id : section.id,
            hidden: block.style.hide_on,
            position: b + 1,
            siblings: column.blocks.length,
          });
      }
    }
    return out;
  });
  const types = $derived(
    new Map(
      store.layout.sections.flatMap((s) =>
        s.columns.flatMap((c) => c.blocks.map((b) => [b.id, b.type] as const)),
      ),
    ),
  );
  /** The one row in the tab order. */
  const current = $derived(
    rows.find((r) => r.id === focusId)?.id ?? rows.find((r) => r.id === store.selectedId)?.id ?? rows[0]?.id,
  );

  function measure(): TreeRow[] {
    const top = tree!.getBoundingClientRect().top;
    return rows.flatMap((row) => {
      const element = tree!.querySelector(`[data-row="${row.id}"]`);
      if (!element) return [];
      const r = element.getBoundingClientRect();
      const rect = { left: 0, right: r.width, top: r.top - top, bottom: r.bottom - top };
      return [
        {
          kind: row.kind,
          id: row.id,
          rect,
          sectionIndex: row.sectionIndex,
          columnId: row.columnId,
          index: row.index,
        },
      ];
    });
  }
  onMount(() =>
    drag.zone({
      id: "layers",
      element: tree!,
      scroller: tree!.closest<HTMLElement>("[data-scroller]") ?? tree!,
      resolve: (p, sections) =>
        treeDrop(measure(), p.y - tree!.getBoundingClientRect().top, sections ? "section" : "block"),
    }),
  );
  const line = $derived(drag.active?.zone === "layers" ? drag.active.drop?.line : undefined);

  // Selecting on the canvas opens and shows the matching row.
  $effect(() => {
    const id = store.selectedId;
    const section = store.selection?.section.id;
    if (section && id !== section && collapsed.includes(section))
      collapsed = collapsed.filter((c) => c !== section);
    focusId = null;
    if (id)
      void tick().then(() => tree?.querySelector(`[data-row="${id}"]`)?.scrollIntoView({ block: "nearest" }));
  });

  async function focus(id: string | undefined) {
    if (!id) return;
    focusId = id;
    await tick();
    tree?.querySelector<HTMLElement>(`[data-row="${id}"]`)?.focus();
  }
  const toggle = (id: string) =>
    (collapsed = collapsed.includes(id) ? collapsed.filter((c) => c !== id) : [...collapsed, id]);

  function choose(row: Row) {
    store.select(row.kind === "column" ? row.parent : row.id, { reveal: true });
  }

  async function key(event: KeyboardEvent, row: Row) {
    if (renaming || event.ctrlKey || event.metaKey || event.target !== event.currentTarget) return;
    const at = rows.indexOf(row);
    if (event.altKey) {
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      event.preventDefault();
      event.stopPropagation();
      if (row.kind === "column") return;
      store.select(row.id);
      store.step(event.key === "ArrowUp" ? -1 : 1);
      await focus(row.id);
      return;
    }
    switch (event.key) {
      case "ArrowDown":
        await focus(rows[at + 1]?.id);
        break;
      case "ArrowUp":
        await focus(rows[at - 1]?.id);
        break;
      case "Home":
        await focus(rows[0]?.id);
        break;
      case "End":
        await focus(rows.at(-1)?.id);
        break;
      case "ArrowRight":
        if (row.kind === "section" && collapsed.includes(row.id)) toggle(row.id);
        else if (rows[at + 1] && rows[at + 1]!.level > row.level) await focus(rows[at + 1]!.id);
        break;
      case "ArrowLeft":
        if (row.kind === "section" && !collapsed.includes(row.id)) toggle(row.id);
        else await focus(row.parent ?? undefined);
        break;
      case "Enter":
      case " ":
        choose(row);
        break;
      case "F2":
        if (row.kind === "section") renaming = row.id;
        break;
      case "Delete":
      case "Backspace": {
        if (row.kind === "column") break;
        store.select(row.id);
        store.remove();
        await tick();
        await focus((rows[at] ?? rows[at - 1])?.id);
        break;
      }
      default:
        return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  function rename(id: string, name: string | null) {
    renaming = null;
    if (name !== null) store.rename(id, name.trim());
    void focus(id);
  }
  const autofocus = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };
</script>

<div class="wrap">
  <ul class={["tree", drag.active && "dragging"]} role="tree" aria-label="Page structure" bind:this={tree}>
    {#each rows as row (row.id)}
      {const type = $derived(types.get(row.id))}
      <li
        role="treeitem"
        aria-level={row.level}
        aria-posinset={row.position}
        aria-setsize={row.siblings}
        aria-selected={row.id === store.selectedId}
        aria-expanded={row.kind === "section" ? !collapsed.includes(row.id) : undefined}
        aria-label="{row.label}{row.hidden.length
          ? `, hidden on ${row.hidden.map((d) => DEVICE_NAME[d].toLowerCase()).join(' and ')}`
          : ''}"
        tabindex={row.id === current ? 0 : -1}
        data-row={row.id}
        class={["row-item", row.kind, row.hidden.includes(store.device) && "dim"]}
        style:--level={row.level}
        onclick={() => choose(row)}
        ondblclick={() => row.kind === "section" && (renaming = row.id)}
        onkeydown={(event) => key(event, row)}
        onpointerenter={() => row.kind !== "column" && (store.hover = { kind: row.kind, id: row.id })}
        onpointerleave={() => (store.hover = null)}
        onpointerdown={(event) =>
          row.kind !== "column" &&
          renaming !== row.id &&
          drag.arm(event, {
            payload: { kind: row.kind, id: row.id },
            label: row.label,
            icon: type ? BLOCKS[type].icon : "layers",
          })}
      >
        {#if row.kind === "section"}
          <button
            type="button"
            class="twist"
            tabindex="-1"
            aria-hidden="true"
            onclick={(event) => {
              event.stopPropagation();
              toggle(row.id);
            }}
          >
            <Icon name={collapsed.includes(row.id) ? "chevron-right" : "chevron-down"} />
          </button>
        {:else}
          <span class="icon"><Icon name={type ? BLOCKS[type].icon : "columns"} /></span>
        {/if}
        {#if renaming === row.id}
          <input
            class="rename"
            aria-label="Section name"
            value={store.layout.sections[row.sectionIndex]?.name || row.label}
            maxlength="80"
            {@attach autofocus}
            onkeydown={(event) => {
              event.stopPropagation();
              if (event.key === "Enter") rename(row.id, event.currentTarget.value);
              else if (event.key === "Escape") rename(row.id, null);
            }}
            onblur={(event) => renaming === row.id && rename(row.id, event.currentTarget.value)}
          />
        {:else}
          <span class="truncate grow">{row.label}</span>
          {#if row.hidden.length}<span class="flag"><Icon name="eye-off" /></span>{/if}
          {#if row.kind === "section"}
            <span class="tools">
              <IconButton
                size="sm"
                icon="edit"
                label="Rename (F2)"
                tabindex={-1}
                onclick={(event) => {
                  event.stopPropagation();
                  renaming = row.id;
                }}
              />
            </span>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
  {#if line}<div class={["line", line.bottom - line.top > 1 && "area"]} style:top="{line.top}px"></div>{/if}
</div>
{#if rows.length === 0}
  <EmptyState compact title="The page is empty" text="Add a block and it appears here.">
    <Button size="sm" icon="plus" onclick={() => (store.panel = "add")}>Add a block</Button>
  </EmptyState>
{:else}
  <p class="keys">
    Drag to reorder, or use <kbd>Alt</kbd> with the arrow keys. <kbd>F2</kbd> renames a section.
  </p>
{/if}

<style>
  .wrap {
    position: relative;
    padding: var(--sp-2);
  }
  .tree {
    display: grid;
  }
  .row-item {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 4px 0 calc(var(--level) * 16px - 12px);
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
    cursor: default;
    user-select: none;
    -webkit-touch-callout: none;
  }
  .section {
    font-weight: 600;
  }
  .row-item.section:not(:first-child) {
    margin-top: 6px;
  }
  .column {
    color: var(--text-2);
  }
  .row-item:hover {
    background: var(--surface-hover);
  }
  .row-item[aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .row-item:focus-visible {
    outline-offset: -2px;
  }
  .dim > * {
    opacity: 0.55;
  }
  .icon,
  .flag {
    display: grid;
    flex: none;
    color: var(--text-3);
  }
  .twist {
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 24px;
    margin-left: -4px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-3);
    cursor: pointer;
  }
  .tools {
    display: none;
  }
  .row-item:hover .tools,
  .row-item:focus-within .tools {
    display: block;
  }
  .rename {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 6px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    outline: none;
  }
  .line {
    position: absolute;
    left: var(--sp-2);
    right: var(--sp-2);
    height: 2px;
    margin-top: calc(var(--sp-2) - 1px);
    border-radius: 1px;
    background: var(--accent);
    pointer-events: none;
  }
  .keys {
    padding: 0 var(--sp-4) var(--sp-4);
    font-size: var(--fs-xs);
    color: var(--text-3);
    line-height: 1.6;
  }
  kbd {
    padding: 1px 4px;
    border: 1px solid var(--border);
    border-radius: 3px;
    background: var(--surface-2);
  }
  @media (pointer: coarse) {
    .row-item {
      height: 40px;
    }
  }
</style>
