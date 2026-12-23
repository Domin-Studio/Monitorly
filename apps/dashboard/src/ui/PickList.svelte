<script lang="ts" module>
  export interface PickItem {
    id: string;
    label: string;
    hint?: string;
    group?: string;
    disabled?: boolean;
  }
</script>

<script lang="ts">
  import Checkbox from "./Checkbox.svelte";
  import Input from "./Input.svelte";

  interface Props {
    items: readonly PickItem[];
    selected?: string[];
    /** Accessible name of the list. */
    label: string;
    empty?: string;
    disabled?: boolean;
    maxHeight?: number;
  }
  let {
    items,
    selected = $bindable([]),
    label,
    empty = "Nothing to choose from yet.",
    disabled = false,
    maxHeight = 240,
  }: Props = $props();
  let query = $state("");
  const shown = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    const list = needle
      ? items.filter((i) => `${i.label} ${i.hint ?? ""} ${i.group ?? ""}`.toLowerCase().includes(needle))
      : items;
    return [...list].sort((a, b) => (a.group ?? "").localeCompare(b.group ?? ""));
  });
  const allShown = $derived(shown.length > 0 && shown.every((i) => selected.includes(i.id)));

  function toggle(id: string, on: boolean) {
    selected = on ? [...selected, id] : selected.filter((v) => v !== id);
  }
  function toggleShown() {
    const ids = shown.filter((i) => !i.disabled).map((i) => i.id);
    selected = allShown ? selected.filter((id) => !ids.includes(id)) : [...new Set([...selected, ...ids])];
  }
</script>

<div class="pick" role="group" aria-label={label}>
  {#if items.length === 0}
    <p class="none">{empty}</p>
  {:else}
    {#if items.length > 6}
      <div class="search">
        <Input
          type="search"
          icon="search"
          placeholder="Search"
          aria-label="Search {label}"
          id={undefined}
          bind:value={query}
          {disabled}
        />
      </div>
    {/if}
    <ul style:max-height="{maxHeight}px">
      {#each shown as item, i (item.id)}
        {#if item.group && item.group !== shown[i - 1]?.group}<li class="group">{item.group}</li>{/if}
        <li>
          <Checkbox
            checked={selected.includes(item.id)}
            disabled={disabled || item.disabled}
            onchange={(on) => toggle(item.id, on)}
          >
            <span class="line">
              <span>{item.label}</span>{#if item.hint}<span class="hint">{item.hint}</span>{/if}
            </span>
          </Checkbox>
        </li>
      {:else}
        <li class="none">No match for “{query}”.</li>
      {/each}
    </ul>
    <div class="foot">
      <span class="num">{selected.length} of {items.length} selected</span>
      <button type="button" onclick={toggleShown} disabled={disabled || !shown.length}>
        {allShown ? "Clear" : query ? "Select matches" : "Select all"}
      </button>
    </div>
  {/if}
</div>

<style>
  .pick {
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .search {
    padding: 6px;
    border-bottom: 1px solid var(--border);
  }
  ul {
    overflow-y: auto;
    padding: 4px 0;
  }
  li {
    padding: 0 10px;
  }
  li :global(.check) {
    display: flex;
    padding: 5px 0;
  }
  .group {
    padding-top: 6px;
    font-size: var(--fs-sm);
    font-weight: 550;
    color: var(--text-2);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 0 8px;
    overflow-wrap: anywhere;
  }
  .hint {
    color: var(--text-3);
    font-size: var(--fs-sm);
  }
  .none {
    padding: 10px 12px;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .foot {
    display: flex;
    justify-content: space-between;
    padding: 5px 10px;
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .foot button {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent-text);
    cursor: pointer;
  }
  .foot button:disabled {
    color: var(--text-3);
  }
</style>
