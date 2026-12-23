<script lang="ts" generics="T extends string">
  interface Props {
    value?: T;
    /** With `href` the tabs are navigation links; otherwise they switch panels in place. */
    items: readonly { id: T; label: string; href?: string; count?: number }[];
    label: string;
    onchange?: (id: T) => void;
  }
  let { value = $bindable(), items, label, onchange }: Props = $props();
  const links = $derived(items.some((item) => item.href));

  function select(id: T) {
    value = id;
    onchange?.(id);
  }
  function key(event: KeyboardEvent, index: number) {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    const next = step
      ? (index + step + items.length) % items.length
      : event.key === "Home"
        ? 0
        : event.key === "End"
          ? items.length - 1
          : -1;
    if (next < 0) return;
    event.preventDefault();
    select(items[next].id);
    const list = (event.currentTarget as HTMLElement).parentElement;
    (list?.children[next] as HTMLElement | undefined)?.focus();
  }
</script>

{#snippet content(item: (typeof items)[number])}
  {item.label}{#if item.count !== undefined}<span class="count num">{item.count}</span>{/if}
{/snippet}

{#if links}
  <nav class="tabs" aria-label={label}>
    {#each items as item (item.id)}
      <a class="tab" href={item.href} aria-current={item.id === value ? "page" : undefined}>
        {@render content(item)}
      </a>
    {/each}
  </nav>
{:else}
  <div class="tabs" role="tablist" aria-label={label}>
    {#each items as item, i (item.id)}
      <button
        type="button"
        role="tab"
        class="tab"
        aria-selected={item.id === value}
        tabindex={item.id === value ? 0 : -1}
        onclick={() => select(item.id)}
        onkeydown={(event) => key(event, i)}
      >
        {@render content(item)}
      </button>
    {/each}
  </div>
{/if}

<style>
  .tabs {
    display: flex;
    gap: var(--sp-5);
    border-bottom: 1px solid var(--border);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tab {
    position: relative;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 38px;
    padding: 0;
    border: 0;
    background: none;
    font-weight: 500;
    color: var(--text-2);
    text-decoration: none;
    cursor: pointer;
  }
  .tab:hover {
    color: var(--text);
  }
  .tab:focus-visible {
    outline-offset: -2px;
    border-radius: var(--radius-sm);
  }
  .tab[aria-selected="true"],
  .tab[aria-current="page"] {
    color: var(--text);
  }
  .tab[aria-selected="true"]::after,
  .tab[aria-current="page"]::after {
    content: "";
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--accent);
  }
  .count {
    color: var(--text-3);
    font-size: var(--fs-sm);
    font-weight: 400;
  }
</style>
