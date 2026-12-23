<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../../lib/api";
  import { Button, Callout, IconButton, Segmented } from "../../ui";
  import type { Device } from "../model/types";
  import { DEVICE_WIDTH, useEditor } from "../store.svelte";

  let { onclose }: { onclose: () => void } = $props();
  const store = useEditor();
  let dialog = $state<HTMLDialogElement>();
  let html = $state("");
  let error = $state("");

  const layout = $derived(store.viewing?.layout ?? store.layout);
  const automatic = $derived(layout.theme.mode === "auto");

  $effect(() => {
    const mode = automatic ? store.scheme : layout.theme.mode;
    const abort = new AbortController();
    api
      .post<string>(
        `${store.path}/preview`,
        { layout: { ...layout, theme: { ...layout.theme, mode } } },
        { as: "text", signal: abort.signal },
      )
      .then((text) => ((html = visitor(text)), (error = "")))
      .catch((e: Error) => {
        if (e.name !== "AbortError") error = e.message;
      });
    return () => abort.abort();
  });

  /** The endpoint renders for editing; the visitor's view has no placeholders and hides what is hidden. */
  function visitor(text: string): string {
    const doc = new DOMParser().parseFromString(text, "text/html");
    for (const el of doc.querySelectorAll(".editor")) el.classList.remove("editor");
    for (const el of doc.querySelectorAll(".placeholder")) (el.closest("[data-block]") ?? el).remove();
    return `<!doctype html>${doc.documentElement.outerHTML}`;
  }

  onMount(() => dialog!.showModal());
</script>

<dialog bind:this={dialog} aria-label="Preview" {onclose} oncancel={onclose}>
  <header>
    <Button size="sm" icon="arrow-left" onclick={onclose}>Back to editing</Button>
    <div class="middle">
      <Segmented
        label="Device"
        size="sm"
        iconOnly
        options={[
          { value: "desktop", label: "Desktop", icon: "desktop" },
          { value: "tablet", label: "Tablet", icon: "tablet" },
          { value: "mobile", label: "Mobile", icon: "phone" },
        ]}
        bind:value={() => store.device as Device, (device) => device && (store.device = device)}
      />
    </div>
    <IconButton
      icon={store.shownScheme === "dark" ? "moon" : "sun"}
      label={automatic ? `Showing ${store.scheme} mode, switch` : `This page is always ${layout.theme.mode}`}
      disabled={!automatic}
      onclick={() => (store.scheme = store.scheme === "dark" ? "light" : "dark")}
    />
  </header>
  <div class={["body", store.device]}>
    {#if error}<Callout tone="danger">{error}</Callout>{/if}
    <iframe
      title="Page as visitors see it"
      sandbox="allow-same-origin"
      srcdoc={html}
      style:max-width={store.device === "desktop" ? undefined : `${DEVICE_WIDTH[store.device]}px`}
    ></iframe>
  </div>
</dialog>

<style>
  dialog {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--surface-2);
    overflow: hidden;
  }
  dialog[open] {
    display: grid;
    grid-template-rows: auto 1fr;
  }
  header {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    padding: 6px var(--sp-3);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  header > :global(:first-child) {
    justify-self: start;
  }
  header > :global(:last-child) {
    justify-self: end;
  }
  .body {
    display: grid;
    justify-items: center;
    min-height: 0;
  }
  .body:not(.desktop) {
    padding: var(--sp-4) 0;
  }
  iframe {
    width: 100%;
    height: 100%;
    border: 0;
    background: var(--surface);
  }
  .body:not(.desktop) iframe {
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
  }
</style>
