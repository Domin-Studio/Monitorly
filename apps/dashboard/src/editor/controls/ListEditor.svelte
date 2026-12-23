<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import { Icon, IconButton } from "../../ui";
  import { indexByMidpoint } from "../model/geometry";
  import { useEditor } from "../store.svelte";

  interface Props {
    items: readonly T[];
    /** Names an item in button labels and announcements. */
    name: (item: T, index: number) => string;
    onchange: (items: T[]) => void;
    item: Snippet<[T, number, (patch: Partial<T>) => void]>;
    empty?: string;
  }
  let { items, name, onchange, item, empty }: Props = $props();
  const store = useEditor();

  let list = $state<HTMLElement>();
  let dragging = $state<{ from: number; to: number }>();

  function move(from: number, to: number) {
    if (to < 0 || to >= items.length || to === from) return;
    const next = [...items];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved!);
    store.seal();
    onchange(next);
    store.say(`Moved ${name(moved!, to)} to position ${to + 1} of ${items.length}`);
  }
  function remove(index: number) {
    const label = name(items[index]!, index);
    store.seal();
    onchange(items.filter((_, i) => i !== index));
    store.say(`Removed ${label}`);
  }
  function patch(index: number, change: Partial<T>) {
    onchange(items.map((old, i) => (i === index ? { ...old, ...change } : old)));
  }

  function start(event: PointerEvent, from: number) {
    if (event.button !== 0) return;
    event.preventDefault();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    handle.focus();
    const track = (e: PointerEvent) => {
      const rows = [...list!.children].map((el) => ({ rect: el.getBoundingClientRect() }));
      const index = indexByMidpoint(rows, e.clientY);
      dragging = { from, to: index > from ? index - 1 : index };
    };
    const stop = () => {
      handle.removeEventListener("pointermove", track);
      if (dragging) move(dragging.from, dragging.to);
      dragging = undefined;
    };
    handle.addEventListener("pointermove", track);
    handle.addEventListener("lostpointercapture", stop, { once: true });
  }
  function key(event: KeyboardEvent, index: number) {
    const delta = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    if (!delta) return;
    event.preventDefault();
    event.stopPropagation();
    const to = index + delta;
    if (to < 0 || to >= items.length) return;
    move(index, to);
    // Rows are keyed by position, so focus follows the moved item by hand.
    queueMicrotask(() => list?.children[to]?.querySelector<HTMLElement>(".handle")?.focus());
  }
  const lineAt = (index: number) =>
    dragging && dragging.to === index && dragging.to !== dragging.from
      ? dragging.to > dragging.from
        ? "after"
        : "before"
      : undefined;
</script>

{#if items.length}
  <ul bind:this={list}>
    {#each items as entry, i (i)}
      <li class={[lineAt(i), dragging?.from === i && "moving"]}>
        <button
          type="button"
          class="handle"
          aria-label="Reorder {name(entry, i)}. Use the up and down arrow keys."
          onpointerdown={(event) => start(event, i)}
          onkeydown={(event) => key(event, i)}
        >
          <Icon name="drag" />
        </button>
        <div class="body">{@render item(entry, i, (change) => patch(i, change))}</div>
        <IconButton size="sm" icon="close" label="Remove {name(entry, i)}" onclick={() => remove(i)} />
      </li>
    {/each}
  </ul>
{:else if empty}
  <p class="empty">{empty}</p>
{/if}

<style>
  ul {
    display: grid;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  li {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 2px;
    padding: 6px 4px 6px 0;
  }
  li + li {
    border-top: 1px solid var(--border);
  }
  .moving {
    opacity: 0.5;
  }
  .before::before,
  .after::after {
    content: "";
    position: absolute;
    inset: -2px 0 auto;
    height: 3px;
    border-radius: 2px;
    background: var(--accent);
  }
  .after::after {
    inset: auto 0 -2px;
  }
  .handle {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-3);
    cursor: grab;
    touch-action: none;
  }
  .handle:hover {
    color: var(--text);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .empty {
    padding: var(--sp-3);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
