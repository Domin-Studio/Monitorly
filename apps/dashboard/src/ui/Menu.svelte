<script lang="ts" module>
  import type { IconName } from "./icons";

  export type MenuItem =
    | {
        label: string;
        icon?: IconName;
        onselect?: () => void;
        href?: string;
        danger?: boolean;
        disabled?: boolean;
        checked?: boolean;
        hint?: string;
      }
    | "separator";
</script>

<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import Popover from "./Popover.svelte";
  import type { Placement } from "./position";

  interface Props {
    items: readonly MenuItem[];
    /** Accessible name; also names the default "more" button. */
    label: string;
    placement?: Placement;
    trigger?: Snippet<[Record<string, unknown>]>;
    header?: Snippet;
  }
  let { items, label, placement = "bottom-end", trigger: customTrigger, header }: Props = $props();
  let panel: HTMLElement | undefined;

  const entries = () => [
    ...(panel?.querySelectorAll<HTMLElement>("[role^=menuitem]:not([aria-disabled])") ?? []),
  ];

  async function opened(element: HTMLElement) {
    panel = element;
    await tick();
    entries()[0]?.focus();
  }
  function key(event: KeyboardEvent) {
    const list = entries();
    const index = list.indexOf(document.activeElement as HTMLElement);
    let next: HTMLElement | undefined;
    if (event.key === "ArrowDown") next = list[(index + 1) % list.length];
    else if (event.key === "ArrowUp") next = list[(index - 1 + list.length) % list.length];
    else if (event.key === "Home") next = list[0];
    else if (event.key === "End") next = list.at(-1);
    else if (event.key === "Tab") panel?.hidePopover();
    else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey) {
      const letter = event.key.toLowerCase();
      next = [...list.slice(index + 1), ...list].find((el) =>
        el.textContent?.trim().toLowerCase().startsWith(letter),
      );
    }
    if (next) {
      event.preventDefault();
      next.focus();
    }
  }
</script>

<Popover {label} {placement} kind="menu" padded={false} onkeydown={key} onopen={opened}>
  {#snippet trigger(props)}
    {#if customTrigger}{@render customTrigger({ ...props })}{:else}<IconButton
        icon="more"
        {label}
        {...props}
      />{/if}
  {/snippet}
  {#snippet children(close)}
    {#if header}<div class="header">{@render header()}</div>{/if}
    <div class="items">
      {#each items as item, i (i)}
        {#if item === "separator"}
          <hr />
        {:else}
          {#snippet content()}
            {#if item.icon}<Icon name={item.icon} />{/if}
            <span class="grow truncate">{item.label}</span>
            {#if item.hint}<span class="hint">{item.hint}</span>{/if}
            {#if item.checked}<Icon name="check" />{/if}
          {/snippet}
          {#if item.href}
            <a role="menuitem" class="item" tabindex="-1" href={item.href} onclick={close}>
              {@render content()}
            </a>
          {:else}
            <button
              type="button"
              role={item.checked === undefined ? "menuitem" : "menuitemradio"}
              aria-checked={item.checked}
              aria-disabled={item.disabled || undefined}
              tabindex="-1"
              class={["item", item.danger && "danger"]}
              onclick={() => {
                if (item.disabled) return;
                close();
                item.onselect?.();
              }}
            >
              {@render content()}
            </button>
          {/if}
        {/if}
      {/each}
    </div>
  {/snippet}
</Popover>

<style>
  .header {
    padding: var(--sp-3);
    border-bottom: 1px solid var(--border);
  }
  .items {
    padding: 4px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 32px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text);
    text-align: left;
    text-decoration: none;
    cursor: pointer;
  }
  .item > :global(svg) {
    color: var(--text-3);
  }
  .item:hover:not([aria-disabled]),
  .item:focus {
    background: var(--surface-hover);
    outline: none;
  }
  .item:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .danger,
  .danger > :global(svg) {
    color: var(--down);
  }
  .item[aria-disabled] {
    color: var(--text-3);
    cursor: not-allowed;
  }
  .hint {
    font-size: var(--fs-xs);
    color: var(--text-3);
  }
  hr {
    margin: 4px -4px;
    border: 0;
    border-top: 1px solid var(--border);
  }
  @media (pointer: coarse) {
    .item {
      min-height: 42px;
    }
  }
</style>
