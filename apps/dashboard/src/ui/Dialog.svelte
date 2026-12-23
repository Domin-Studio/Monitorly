<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import IconButton from "./IconButton.svelte";

  interface Props {
    open?: boolean;
    title: string;
    description?: string;
    size?: "sm" | "md" | "lg";
    /** `right` turns the dialog into a drawer. */
    side?: "center" | "right";
    /** Blocks Escape and the backdrop, e.g. while a one-time secret is on screen. */
    persistent?: boolean;
    onclose?: () => void;
    /** Wraps body and footer in a form so that Enter submits. */
    onsubmit?: () => void;
    footer?: Snippet;
    children: Snippet;
  }
  let {
    open = $bindable(false),
    title,
    description,
    size = "md",
    side = "center",
    persistent = false,
    onclose,
    onsubmit,
    footer,
    children,
  }: Props = $props();
  const id = $props.id();
  let element = $state<HTMLDialogElement>();
  let pressedBackdrop = false;

  $effect(() => {
    if (!element) return;
    if (open && !element.open) element.showModal();
    else if (!open && element.open) element.close();
  });

  function closed() {
    if (!untrack(() => open)) return;
    open = false;
    onclose?.();
  }
  function dismiss() {
    open = false;
    onclose?.();
  }
</script>

{#snippet inner()}
  <div class="body">{@render children()}</div>
  {#if footer}<footer>{@render footer()}</footer>{/if}
{/snippet}

<dialog
  bind:this={element}
  class={[side, size]}
  aria-labelledby="{id}-title"
  aria-describedby={description ? `${id}-description` : undefined}
  onclose={closed}
  oncancel={(event) => {
    if (persistent) event.preventDefault();
  }}
  onpointerdown={(event) => (pressedBackdrop = event.target === element)}
  onclick={(event) => {
    // Only when the press also started on the backdrop, so a text selection may end outside.
    if (event.target === element && pressedBackdrop && !persistent) dismiss();
  }}
>
  {#if open}
    <div class="frame">
      <header>
        <div>
          <h2 id="{id}-title">{title}</h2>
          {#if description}<p id="{id}-description" class="description">{description}</p>{/if}
        </div>
        {#if !persistent}
          <IconButton icon="close" label="Close" size="sm" onclick={dismiss} />
        {/if}
      </header>
      {#if onsubmit}
        <form
          novalidate
          onsubmit={(event) => {
            event.preventDefault();
            onsubmit();
          }}
        >
          {@render inner()}
        </form>
      {:else}
        {@render inner()}
      {/if}
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: calc(100vw - 32px);
    max-height: calc(100dvh - 48px);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    overflow: hidden;
  }
  dialog[open] {
    display: flex;
  }
  dialog::backdrop {
    background: rgb(10 13 20 / 0.45);
  }
  .sm {
    max-width: 420px;
  }
  .md {
    max-width: 560px;
  }
  .lg {
    max-width: 820px;
  }
  .right {
    height: 100dvh;
    max-height: none;
    margin: 0 0 0 auto;
    border-width: 0 0 0 1px;
    border-radius: 0;
  }
  .frame,
  form {
    display: flex;
    flex-direction: column;
    min-height: 0;
    width: 100%;
    flex: 1;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: var(--sp-4);
    padding: var(--sp-4) var(--sp-4) var(--sp-3) var(--sp-5);
  }
  h2 {
    line-height: 28px;
  }
  .description {
    color: var(--text-2);
    font-size: var(--fs-sm);
    max-width: 60ch;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--sp-1) var(--sp-5) var(--sp-5);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-5);
    border-top: 1px solid var(--border);
  }
  @media (max-width: 560px) {
    .center {
      margin-bottom: 0;
      width: 100vw;
      max-width: none;
      border-radius: var(--radius-lg) var(--radius-lg) 0 0;
      border-width: 1px 0 0;
    }
    header,
    .body,
    footer {
      padding-left: var(--sp-4);
    }
    .body,
    footer {
      padding-right: var(--sp-4);
    }
  }
</style>
