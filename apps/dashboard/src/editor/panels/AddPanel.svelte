<script lang="ts">
  import { onMount } from "svelte";
  import { Icon, Input } from "../../ui";
  import Schematic from "../controls/Schematic.svelte";
  import { useDrag } from "../dnd.svelte";
  import { BLOCKS, GROUPS, LIBRARY, TEMPLATES, starterBlock, type SectionTemplate } from "../model/catalog";
  import type { BlockType } from "../model/types";
  import { useEditor } from "../store.svelte";

  interface Props {
    /** The sheet on phones covers the canvas, so there is nowhere to drag to. */
    touch?: boolean;
    oninserted?: () => void;
  }
  let { touch = false, oninserted }: Props = $props();
  const store = useEditor();
  const drag = useDrag();
  let query = $state("");
  let search = $state<HTMLInputElement>();

  const needle = $derived(query.trim().toLowerCase());
  const matches = (...texts: string[]) => texts.some((t) => t.toLowerCase().includes(needle));
  const templates = $derived(TEMPLATES.filter((t) => matches(t.name, t.description)));
  const groups = $derived(
    GROUPS.map((g) => ({
      ...g,
      blocks: LIBRARY.filter(
        (t) => BLOCKS[t].group === g.id && matches(BLOCKS[t].name, BLOCKS[t].description, BLOCKS[t].keywords),
      ),
    })).filter((g) => g.blocks.length),
  );

  // Opened from a "+" on the canvas: typing narrows the list straight away.
  onMount(() => {
    if (store.insertAt && matchMedia("(pointer: fine)").matches) search?.focus();
    return () => (store.insertAt = null);
  });

  const place = $derived.by(() => {
    const at = store.insertAt;
    if (at) return at.kind === "section" ? "as a new section at the marked place" : "at the marked place";
    const s = store.selection;
    if (s?.kind === "block") return `below “${store.labelOf(s.block.id)}”`;
    if (s?.kind === "section") return `into “${store.labelOf(s.section.id)}”`;
    return "at the end of the page";
  });

  function add(type: BlockType) {
    store.insert(type);
    oninserted?.();
  }
  function addTemplate(t: SectionTemplate) {
    store.insertTemplate(t);
    oninserted?.();
  }
</script>

<div class="top">
  <Input
    type="search"
    icon="search"
    placeholder="Search blocks"
    aria-label="Search blocks"
    bind:value={query}
    bind:element={search}
  />
  <p class="place" aria-live="polite">
    {touch ? `Tap adds ${place}.` : `Click adds ${place}. Drag to choose the spot.`}
  </p>
</div>

{#each groups as group (group.id)}
  <section aria-labelledby="group-{group.id}">
    <h3 id="group-{group.id}">{group.name}</h3>
    <ul class="blocks">
      {#each group.blocks as type (type)}
        <li>
          <button
            type="button"
            class="item"
            title={BLOCKS[type].description}
            onclick={() => add(type)}
            onpointerdown={(event) =>
              drag.arm(event, {
                payload: { kind: "new-block", create: () => starterBlock(type) },
                label: BLOCKS[type].name,
                icon: BLOCKS[type].icon,
              })}
          >
            <span class="picture"><Schematic {type} /></span>
            <span class="name">{BLOCKS[type].name}</span>
            <span class="sr-only">. {BLOCKS[type].description}</span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/each}

{#if templates.length}
  <section aria-labelledby="group-templates">
    <h3 id="group-templates">Ready-made sections</h3>
    <ul class="templates">
      {#each templates as t (t.id)}
        <li>
          <button
            type="button"
            class="item template"
            onclick={() => addTemplate(t)}
            onpointerdown={(event) =>
              drag.arm(event, {
                payload: { kind: "new-section", template: t },
                label: t.name,
                icon: "layers",
              })}
          >
            <span class="shape" aria-hidden="true">
              {#each t.shape as column, i (i)}
                <span style:flex={column.span}>
                  {#each column.blocks.slice(0, 3) as type, n (n)}<Icon name={BLOCKS[type].icon} />{/each}
                </span>
              {/each}
            </span>
            <span class="words">
              <span class="name">{t.name}</span>
              <span class="description">{t.description}</span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
{#if !groups.length && !templates.length}
  <p class="none">No block matches “{query}”.</p>
{/if}

<style>
  .top {
    position: sticky;
    top: 0;
    z-index: 1;
    display: grid;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-4);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .place {
    font-size: var(--fs-xs);
    color: var(--text-2);
    min-height: 2.8em;
    line-height: 1.4;
  }
  section {
    padding: var(--sp-4) var(--sp-4) 0;
  }
  section:last-of-type {
    padding-bottom: var(--sp-5);
  }
  h3 {
    margin-bottom: var(--sp-2);
    font-size: var(--fs-sm);
  }
  .blocks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(108px, 1fr));
    gap: var(--sp-2);
  }
  .templates {
    display: grid;
    gap: var(--sp-2);
  }
  .item {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    text-align: left;
    cursor: grab;
    user-select: none;
    -webkit-touch-callout: none;
    transition: border-color var(--ease);
    overflow: hidden;
  }
  .item:hover {
    border-color: var(--text-3);
  }
  .item:active {
    background: var(--surface-2);
  }
  .picture {
    display: block;
    align-self: stretch;
    padding: 6px;
    background: var(--surface-2);
    border-bottom: 1px solid var(--border);
  }
  .name {
    font-size: var(--fs-sm);
    font-weight: 550;
    line-height: 1.3;
  }
  .blocks .name {
    display: block;
    padding: 6px 8px 7px;
  }
  .template {
    flex-direction: row;
    align-items: center;
    gap: var(--sp-3);
    padding: 8px;
  }
  .shape {
    display: flex;
    gap: 3px;
    flex: none;
    width: 84px;
    height: 52px;
  }
  .shape > span {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    align-items: center;
    align-content: center;
    justify-content: center;
    min-width: 0;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .words {
    display: grid;
    gap: 1px;
  }
  .description {
    font-size: var(--fs-xs);
    color: var(--text-2);
    line-height: 1.35;
  }
  .none {
    padding: var(--sp-4);
    color: var(--text-2);
  }
</style>
