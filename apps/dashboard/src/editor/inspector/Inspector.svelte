<script lang="ts">
  import { Button, Field, Icon, IconButton, Input, Menu, Tabs } from "../../ui";
  import ColumnGlyph from "../controls/ColumnGlyph.svelte";
  import { BLOCKS, COLUMN_PRESETS, sectionLabel } from "../model/catalog";
  import { useEditor } from "../store.svelte";
  import BlockFields from "./BlockFields.svelte";
  import StyleFields from "./StyleFields.svelte";

  let { onshortcuts, onclose }: { onshortcuts: () => void; onclose?: () => void } = $props();
  const store = useEditor();
  const s = $derived(store.selection);
  let tab = $state<"content" | "style">("content");
  const spans = $derived(s ? s.section.columns.map((c) => c.span) : []);
  const same = (a: number[], b: number[]) => a.length === b.length && a.every((n, i) => n === b[i]);
</script>

{#if s}
  <header>
    <span class="icon"><Icon name={s.kind === "block" ? BLOCKS[s.block.type].icon : "layers"} /></span>
    <div class="grow">
      <h2 class="truncate">{s.kind === "block" ? BLOCKS[s.block.type].name : "Section"}</h2>
      {#if s.kind === "block"}
        <button type="button" class="crumb truncate" onclick={() => store.selectParent()}>
          In {sectionLabel(s.section, s.sectionIndex)}
        </button>
      {/if}
    </div>
    <Menu
      label="More actions"
      items={[
        { label: "Duplicate", icon: "copy", hint: "Ctrl D", onselect: () => store.duplicate() },
        { label: "Copy", icon: "copy", hint: "Ctrl C", onselect: () => store.copy() },
        { label: "Paste after", hint: "Ctrl V", onselect: () => store.paste() },
        "separator",
        { label: "Move up", icon: "arrow-up", hint: "Alt ↑", onselect: () => store.step(-1) },
        { label: "Move down", icon: "arrow-down", hint: "Alt ↓", onselect: () => store.step(1) },
        ...(s.kind === "block" && s.section.columns.length > 1
          ? [
              {
                label: "Move to the left column",
                icon: "arrow-left" as const,
                hint: "Alt ←",
                onselect: () => store.sidestep(-1),
              },
              {
                label: "Move to the right column",
                icon: "arrow-right" as const,
                hint: "Alt →",
                onselect: () => store.sidestep(1),
              },
            ]
          : []),
        "separator",
        { label: "Delete", icon: "trash", danger: true, hint: "Del", onselect: () => store.remove() },
      ]}
    />
    {#if onclose}<IconButton icon="close" label="Close" onclick={onclose} />{/if}
  </header>
  <div class="tabs">
    <Tabs
      label="Properties"
      items={[
        { id: "content", label: s.kind === "block" ? "Content" : "Layout" },
        { id: "style", label: "Style" },
      ]}
      bind:value={tab}
    />
  </div>
  <div class="fields" role="tabpanel" aria-label={tab === "content" ? "Content" : "Style"}>
    {#key store.selectedId}
      {#if tab === "style"}
        <StyleFields
          id={store.selectedId!}
          style={s.kind === "block" ? s.block.style : s.section.style}
          section={s.kind === "section"}
        />
      {:else if s.kind === "block"}
        <BlockFields block={s.block} />
      {:else}
        <Field label="Name" optional help="Only shown here, in the layers list.">
          <Input
            maxlength={80}
            placeholder={sectionLabel({ ...s.section, name: "" }, s.index)}
            bind:value={() => s.section.name, (name) => store.rename(s.section.id, String(name))}
          />
        </Field>
        <Field
          label="Columns"
          group
          help="Drag a divider on the page to change widths. Columns stack on phones."
        >
          <div class="presets">
            {#each COLUMN_PRESETS as preset (preset.name)}
              <button
                type="button"
                aria-label={preset.name}
                title={preset.name}
                aria-pressed={same(preset.spans, spans)}
                onclick={() => store.setColumns(s.section.id, preset.spans)}
              >
                <ColumnGlyph spans={preset.spans} />
              </button>
            {/each}
          </div>
        </Field>
        {#if s.section.columns.length > 1}
          <Field label="Column widths" group help="In twelfths of the section.">
            <ul class="widths">
              {#each s.section.columns as column, i (column.id)}
                <li>
                  <span>Column {i + 1}</span>
                  <span class="num">{column.span}</span>
                  <IconButton
                    size="sm"
                    icon="arrow-left"
                    label="Move column {i + 1} left"
                    disabled={i === 0}
                    onclick={() => store.moveColumn(column.id, -1)}
                  />
                  <IconButton
                    size="sm"
                    icon="arrow-right"
                    label="Move column {i + 1} right"
                    disabled={i === s.section.columns.length - 1}
                    onclick={() => store.moveColumn(column.id, 1)}
                  />
                  <IconButton
                    size="sm"
                    icon="trash"
                    danger
                    label="Remove column {i + 1}, keep its blocks"
                    onclick={() => store.removeColumn(column.id)}
                  />
                </li>
              {/each}
            </ul>
          </Field>
        {/if}
      {/if}
    {/key}
  </div>
{:else}
  <header>
    <h2 class="grow">Nothing selected</h2>
    {#if onclose}<IconButton icon="close" label="Close" onclick={onclose} />{/if}
  </header>
  <div class="fields idle">
    <p>
      Click anything on the page to change it. Double-click a heading or text to write directly on the page.
    </p>
    <div class="actions">
      <Button size="sm" icon="plus" onclick={() => (store.panel = "add")}>Add a block</Button>
      <Button size="sm" icon="palette" onclick={() => (store.panel = "theme")}>Change the theme</Button>
      <Button size="sm" icon="settings" onclick={() => (store.panel = "page")}>Page settings</Button>
      <Button size="sm" icon="help" variant="ghost" onclick={onshortcuts}>Keyboard shortcuts</Button>
    </div>
  </div>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: 52px;
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-4);
  }
  h2 {
    font-size: var(--fs-md);
  }
  .icon {
    display: grid;
    color: var(--text-3);
  }
  .crumb {
    display: block;
    max-width: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-2);
    font-size: var(--fs-xs);
    line-height: 1.35;
    cursor: pointer;
  }
  .crumb:hover {
    color: var(--text);
    text-decoration: underline;
  }
  .tabs {
    padding: 0 var(--sp-4);
  }
  .fields {
    display: grid;
    gap: var(--sp-4);
    padding: var(--sp-4);
    align-content: start;
  }
  .idle p {
    color: var(--text-2);
  }
  .actions {
    display: grid;
    gap: var(--sp-2);
    justify-items: start;
  }
  .presets {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
  }
  .presets button {
    display: grid;
    place-items: center;
    height: 40px;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text-3);
    cursor: pointer;
  }
  .presets button:hover {
    border-color: var(--text-3);
    color: var(--text-2);
  }
  .presets button[aria-pressed="true"] {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
    color: var(--accent-text);
  }
  .widths {
    display: grid;
  }
  .widths li {
    display: grid;
    grid-template-columns: 1fr 24px auto auto auto;
    align-items: center;
    font-size: var(--fs-sm);
  }
</style>
