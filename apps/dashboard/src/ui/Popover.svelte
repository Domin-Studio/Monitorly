<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import { place, type Placement } from "./position";

  interface TriggerProps {
    popovertarget: string;
    "aria-expanded": boolean;
    "aria-haspopup": "dialog" | "menu";
  }
  interface Props {
    open?: boolean;
    placement?: Placement;
    /** Accessible name of the panel. */
    label: string;
    kind?: "dialog" | "menu";
    padded?: boolean;
    /** Spread the argument onto a button: `{#snippet trigger(props)}<Button {...props}>…`. */
    trigger: Snippet<[TriggerProps]>;
    children: Snippet<[() => void]>;
    onkeydown?: (event: KeyboardEvent) => void;
    onopen?: (panel: HTMLElement) => void;
  }
  let {
    open = $bindable(false),
    placement = "bottom-start",
    label,
    kind = "dialog",
    padded = true,
    trigger,
    children,
    onkeydown,
    onopen,
  }: Props = $props();
  const id = $props.id();
  let anchor = $state<HTMLElement>();
  let panel = $state<HTMLElement>();

  const reposition = () => {
    const target = anchor?.firstElementChild;
    if (panel && target) place(target.getBoundingClientRect(), panel, placement);
  };
  const close = () => panel?.hidePopover();

  $effect(() => {
    if (!open) return;
    // Capture phase also sees scrolling containers.
    addEventListener("scroll", reposition, true);
    addEventListener("resize", reposition);
    return () => {
      removeEventListener("scroll", reposition, true);
      removeEventListener("resize", reposition);
    };
  });
</script>

<span class="anchor" bind:this={anchor}>
  {@render trigger({ popovertarget: id, "aria-expanded": open, "aria-haspopup": kind })}
</span>
<div
  bind:this={panel}
  {id}
  popover="auto"
  role={kind}
  aria-label={label}
  tabindex="-1"
  class={["panel", padded && "padded"]}
  {onkeydown}
  onbeforetoggle={(event) => (open = event.newState === "open")}
  ontoggle={async (event) => {
    open = event.newState === "open";
    // The content decides the size, and with it on which side of the trigger the panel fits.
    await tick();
    if (open && panel) {
      reposition();
      onopen?.(panel);
    }
  }}
>
  {#if open}{@render children(close)}{/if}
</div>

<style>
  .anchor {
    display: inline-flex;
    min-width: 0;
  }
  .panel {
    position: fixed;
    inset: auto;
    margin: 0;
    min-width: 180px;
    max-width: calc(100vw - 16px);
    max-height: min(520px, calc(100dvh - 16px));
    overflow-y: auto;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
  }
  .panel:focus-visible {
    outline: none;
  }
  .padded {
    padding: var(--sp-3);
  }
</style>
