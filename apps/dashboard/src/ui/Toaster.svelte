<script lang="ts">
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import { dismissToast, toasts } from "./toast.svelte";

  let host = $state<HTMLElement>();
  $effect(() => {
    if (!host || toasts.length === 0) return;
    // Re-opening moves the host above dialogs that joined the top layer in the meantime.
    host.hidePopover();
    host.showPopover();
  });
</script>

<div
  bind:this={host}
  popover="manual"
  class="toaster"
  role="region"
  aria-label="Notifications"
  aria-live="polite"
>
  {#each toasts as item (item.id)}
    <div class="toast {item.kind}" role={item.kind === "error" ? "alert" : undefined}>
      <Icon name={item.kind === "success" ? "success" : item.kind === "error" ? "error" : "info"} />
      <p>{item.message}</p>
      {#if item.action}
        <button
          type="button"
          class="action"
          onclick={() => {
            item.action?.run();
            dismissToast(item.id);
          }}
        >
          {item.action.label}
        </button>
      {/if}
      <IconButton icon="close" label="Dismiss" size="sm" onclick={() => dismissToast(item.id)} />
    </div>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    inset: auto 16px 16px auto;
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    width: min(380px, calc(100vw - 32px));
    overflow: visible;
  }
  .toaster:popover-open {
    display: grid;
    gap: 8px;
  }
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 6px 6px 6px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    animation: rise 180ms cubic-bezier(0.2, 0, 0, 1);
  }
  .toast > :global(svg) {
    margin-top: 6px;
    color: var(--text-3);
  }
  .success > :global(svg:first-child) {
    color: var(--up);
  }
  .error > :global(svg:first-child) {
    color: var(--down);
  }
  p {
    flex: 1;
    min-width: 0;
    padding: 4px 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .action {
    height: 28px;
    border: 0;
    background: none;
    color: var(--accent-text);
    font-weight: 550;
    cursor: pointer;
  }
  @keyframes rise {
    from {
      transform: translateY(6px);
    }
  }
</style>
