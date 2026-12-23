<script lang="ts">
  import { onMount, tick } from "svelte";
  import { route } from "../lib/location.svelte";
  import { session } from "../lib/session.svelte";
  import {
    Button,
    Callout,
    EmptyState,
    Icon,
    IconButton,
    Menu,
    Segmented,
    Skeleton,
    confirm,
    toast,
    tooltip,
  } from "../ui";
  import type { IconName } from "../ui/icons";
  import Canvas from "./canvas/Canvas.svelte";
  import FullPreview from "./dialogs/FullPreview.svelte";
  import PublishDialog from "./dialogs/PublishDialog.svelte";
  import ShortcutsDialog from "./dialogs/ShortcutsDialog.svelte";
  import { DragController, provideDrag } from "./dnd.svelte";
  import Inspector from "./inspector/Inspector.svelte";
  import type { Device } from "./model/types";
  import AddPanel from "./panels/AddPanel.svelte";
  import HistoryPanel from "./panels/HistoryPanel.svelte";
  import LayersPanel from "./panels/LayersPanel.svelte";
  import PagePanel from "./panels/PagePanel.svelte";
  import ThemePanel from "./panels/ThemePanel.svelte";
  import SaveStatus from "./SaveStatus.svelte";
  import { EditorStore, provideEditor, type PanelId } from "./store.svelte";

  let { pageId }: { pageId: string } = $props();

  // The route remounts this component for another page, so the identifier is fixed for its lifetime.
  // svelte-ignore state_referenced_locally
  const store = provideEditor(new EditorStore(session.base, pageId));
  const drag = provideDrag(new DragController(store));

  let loaded = $state(false);
  let error = $state("");
  let publishing = $state(false);
  let shortcuts = $state(false);
  let previewing = $state(false);
  let width = $state(window.innerWidth);
  let busy = $state(false);
  let root = $state<HTMLElement>();
  /** Phones show one sheet at a time above the canvas. */
  let sheet = $state<PanelId | "inspector" | null>(null);

  const phone = $derived(width < 760);
  /** Tablets show panels over the canvas instead of beside it. */
  const narrow = $derived(width < 1180);
  /** The inspector covers the canvas only where both cannot fit; docked, it stays put so the zoom does too. */
  const overlay = $derived(width < 960);

  const PANELS: { id: PanelId; label: string; icon: IconName }[] = [
    { id: "add", label: "Add", icon: "plus" },
    { id: "layers", label: "Layers", icon: "layers" },
    { id: "theme", label: "Theme", icon: "palette" },
    { id: "page", label: "Page", icon: "settings" },
    { id: "history", label: "Versions", icon: "history" },
  ];
  const TITLES: Record<PanelId, string> = {
    add: "Add blocks",
    layers: "Layers",
    theme: "Theme",
    page: "Page settings",
    history: "Version history",
  };
  const openPanel = $derived(phone ? (sheet === "inspector" ? null : sheet) : store.panel);

  async function load() {
    error = "";
    try {
      await store.load();
      loaded = true;
      if (narrow) store.panel = null;
      if (phone) store.device = "mobile";
      void store.loadSources();
    } catch (e) {
      error = (e as Error).message;
    }
  }

  onMount(() => {
    void load();
    const unguard = route.guard(async () => {
      if (store.clean || (await store.flush())) return true;
      return confirm({
        title: "Leave without saving",
        message: "The latest changes could not be saved. They are lost when you leave this page.",
        confirmLabel: "Leave page",
        danger: true,
      });
    });
    return () => {
      unguard();
      store.stop();
      drag.cancel();
    };
  });

  function show(id: PanelId) {
    if (phone) sheet = sheet === id ? null : id;
    else store.panel = store.panel === id ? null : id;
  }
  // "Add below" on the canvas and links in the inspector open panels through the store.
  $effect(() => {
    if (phone && store.panel && store.panel !== "add") sheet = store.panel;
  });
  $effect(() => {
    if (openPanel !== "history") store.viewing = null;
  });
  function editSelected() {
    if (phone) openSheet();
    else {
      store.inspector = true;
      void tick().then(() =>
        root?.querySelector<HTMLElement>(".inspector .fields :is(input, textarea, select, button)")?.focus(),
      );
    }
  }

  /** The sheet takes the lower part of the screen, so what it edits is scrolled into the rest. */
  async function openSheet() {
    sheet = "inspector";
    await tick();
    if (store.selectedId) store.reveal(store.selectedId);
  }

  async function restore() {
    const viewing = store.viewing;
    if (!viewing) return;
    busy = true;
    try {
      await store.restore(viewing.version.version);
      toast.success(`Version ${viewing.version.version} is now the draft`, {
        label: "Undo",
        run: store.undo,
      });
      if (phone) sheet = null;
      else store.panel = "layers";
    } catch (e) {
      toast.error(e);
    } finally {
      busy = false;
    }
  }

  async function resolveConflict(keep: boolean) {
    busy = true;
    try {
      if (keep) await store.overwrite();
      else await store.reload();
    } catch (e) {
      toast.error(e);
    } finally {
      busy = false;
    }
  }

  const typing = (target: EventTarget | null) =>
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement ||
      (target instanceof HTMLInputElement &&
        !["checkbox", "radio", "range", "color", "button"].includes(target.type)));

  function keydown(event: KeyboardEvent) {
    if (!loaded || event.defaultPrevented || document.querySelector("dialog[open]")) return;
    const command = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    const run = (action: () => void) => {
      event.preventDefault();
      action();
    };
    if (command && key === "s") return run(() => void store.flush());
    if (command && event.shiftKey && key === "p") return run(() => (previewing = true));
    if (typing(event.target)) return;
    if (store.viewing) {
      if (key === "escape") run(() => (store.viewing = null));
      return;
    }
    if (command) {
      if (key === "z") return run(event.shiftKey ? store.redo : store.undo);
      if (key === "y") return run(store.redo);
      if (key === "d") return run(() => store.duplicate());
      // Text selected elsewhere on the page keeps the browser's own copy.
      if (!getSelection()?.isCollapsed) return;
      if (key === "c" && store.selectedId) return run(() => void store.copy());
      if (key === "x" && store.selectedId) return run(() => store.cut());
      if (key === "v") return run(() => store.paste());
      return;
    }
    if (event.altKey) {
      if (key === "arrowup") run(() => store.step(-1));
      else if (key === "arrowdown") run(() => store.step(1));
      else if (key === "arrowleft") run(() => store.sidestep(-1));
      else if (key === "arrowright") run(() => store.sidestep(1));
      return;
    }
    if (key === "?") return run(() => (shortcuts = true));
    if (key === "escape" && !document.querySelector(":popover-open")) {
      if (store.insertAt) run(() => (store.insertAt = null));
      else if (store.selectedId) run(() => store.selectParent());
      return;
    }
    // Buttons and other controls use these keys themselves.
    const canvas =
      (event.target as HTMLElement).closest?.("[role=application]") || event.target === document.body;
    if (canvas && (key === "delete" || key === "backspace") && store.selectedId)
      return run(() => store.remove());
    const panel = PANELS[Number(key) - 1];
    if (panel) run(() => show(panel.id));
  }

  const ZOOMS = [
    { value: "fit", label: "Fit" },
    { value: 1, label: "100%" },
    { value: 0.75, label: "75%" },
    { value: 0.5, label: "50%" },
  ] as const;
  const active = $derived(drag.active);
</script>

<svelte:window
  bind:innerWidth={width}
  onkeydown={keydown}
  ononline={store.online}
  onbeforeunload={(event) => {
    if (!store.clean) event.preventDefault();
  }}
/>

<div class={["editor", phone && "phone", narrow && "narrow", overlay && "overlay"]} bind:this={root}>
  <header class="topbar">
    <div class="side">
      <IconButton
        icon="arrow-left"
        label="Back to status pages"
        onclick={() => void route.go("/status-pages")}
      />
      {#if loaded}
        <h1 class="truncate">{store.page.name}</h1>
        <SaveStatus />
      {/if}
    </div>
    {#if loaded}
      {#if !phone}
        <div class="middle">
          <Segmented
            label="Device"
            size="sm"
            iconOnly
            options={[
              { value: "desktop", label: `Desktop, ${store.desktopWidth} pixels`, icon: "desktop" },
              { value: "tablet", label: "Tablet, 820 pixels", icon: "tablet" },
              { value: "mobile", label: "Mobile, 390 pixels", icon: "phone" },
            ]}
            bind:value={() => store.device as Device, (device) => device && (store.device = device)}
          />
          <Menu
            label="Zoom"
            placement="bottom"
            items={ZOOMS.map((z) => ({
              label: z.label,
              checked: store.zoom === z.value,
              onselect: () => (store.zoom = z.value),
            }))}
          >
            {#snippet trigger(props)}
              <Button size="sm" variant="ghost" iconEnd="chevron-down" aria-label="Zoom" {...props}>
                {ZOOMS.find((z) => z.value === store.zoom)?.label}
              </Button>
            {/snippet}
          </Menu>
          <IconButton
            size="sm"
            icon={store.shownScheme === "dark" ? "moon" : "sun"}
            label={store.layout.theme.mode === "auto"
              ? `Showing ${store.scheme} mode, switch to ${store.scheme === "dark" ? "light" : "dark"}`
              : `This page is always ${store.layout.theme.mode}`}
            disabled={store.layout.theme.mode !== "auto"}
            onclick={() => (store.scheme = store.scheme === "dark" ? "light" : "dark")}
          />
        </div>
      {/if}
      <div class="side end">
        <IconButton
          size="sm"
          icon="undo"
          label="Undo (Ctrl+Z)"
          disabled={!store.canUndo || !!store.viewing}
          onclick={store.undo}
        />
        <IconButton
          size="sm"
          icon="redo"
          label="Redo (Ctrl+Shift+Z)"
          disabled={!store.canRedo || !!store.viewing}
          onclick={store.redo}
        />
        {#if phone}
          <Menu
            label="More"
            items={[
              { label: "Preview", icon: "eye", onselect: () => (previewing = true) },
              {
                label: "Desktop width",
                icon: "desktop",
                checked: store.device === "desktop",
                onselect: () => (store.device = "desktop"),
              },
              {
                label: "Tablet width",
                icon: "tablet",
                checked: store.device === "tablet",
                onselect: () => (store.device = "tablet"),
              },
              {
                label: "Mobile width",
                icon: "phone",
                checked: store.device === "mobile",
                onselect: () => (store.device = "mobile"),
              },
              ...(store.page.published_version
                ? [
                    "separator" as const,
                    {
                      label: "View live page",
                      icon: "external" as const,
                      href: `/status/${store.page.slug}`,
                    },
                  ]
                : []),
            ]}
          />
        {:else}
          <IconButton
            size="sm"
            icon="help"
            label="Keyboard shortcuts (?)"
            onclick={() => (shortcuts = true)}
          />
          {#if store.page.published_version}
            <a
              class="live"
              href="/status/{store.page.slug}"
              target="_blank"
              rel="noopener"
              aria-label="View live page"
              {@attach tooltip("View live page")}
            >
              <Icon name="external" />
            </a>
          {/if}
          <Button icon="eye" onclick={() => (previewing = true)}>Preview</Button>
        {/if}
        <Button variant="primary" disabled={!!store.viewing} onclick={() => (publishing = true)}>
          Publish
        </Button>
      </div>
    {/if}
  </header>

  {#if error}
    <div class="message">
      <EmptyState title="The page could not be opened" text={error}>
        <Button onclick={load}>Try again</Button>
      </EmptyState>
    </div>
  {:else if !loaded}
    <div class="message"><Skeleton rows={6} height={48} /></div>
  {:else}
    <div class="workspace">
      {#if !phone}
        <div class="rail" role="toolbar" aria-orientation="vertical" aria-label="Panels">
          {#each PANELS as p, i (p.id)}
            <button
              type="button"
              aria-pressed={store.panel === p.id}
              {@attach tooltip(`${TITLES[p.id]} (${i + 1})`, "right")}
              onclick={() => show(p.id)}
            >
              <Icon name={p.icon} size={20} /><span>{p.label}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#if openPanel}
        <aside class="panel" aria-label={TITLES[openPanel]}>
          <header>
            <h2>{TITLES[openPanel]}</h2>
            <IconButton
              size="sm"
              icon="close"
              label="Close panel"
              onclick={() => (phone ? (sheet = null) : (store.panel = null))}
            />
          </header>
          <div class="scroll" data-scroller>
            {#if openPanel === "add"}<AddPanel touch={phone} oninserted={() => phone && (sheet = null)} />
            {:else if openPanel === "layers"}<LayersPanel />
            {:else if openPanel === "theme"}<ThemePanel />
            {:else if openPanel === "page"}<PagePanel />
            {:else}<HistoryPanel />{/if}
          </div>
        </aside>
      {/if}

      <main class="center">
        {#if store.saveState === "conflict"}
          <div class="notice">
            <Callout tone="warning" title="Someone else saved this page">
              Saving is paused. Load their version, or replace it with yours.
              {#snippet action()}
                <div class="row wrap">
                  <Button size="sm" disabled={busy} onclick={() => resolveConflict(false)}>
                    Load their version
                  </Button>
                  <Button size="sm" variant="danger" disabled={busy} onclick={() => resolveConflict(true)}>
                    Replace with mine
                  </Button>
                </div>
              {/snippet}
            </Callout>
          </div>
        {:else if store.saveState === "error"}
          <div class="notice">
            <Callout tone="danger" title="The draft was not saved">
              {store.saveMessage}
              {#snippet action()}<Button size="sm" onclick={() => void store.flush()}>
                  Try again
                </Button>{/snippet}
            </Callout>
          </div>
        {:else if store.previewError}
          <div class="notice">
            <Callout tone="warning" title="The preview is out of date">
              {store.previewError} Your changes are kept.
            </Callout>
          </div>
        {/if}
        {#if store.viewing}
          <div class="viewing">
            <p>
              <strong>Version {store.viewing.version.version}</strong>
              <span class="muted">Read only. Your draft is unchanged.</span>
            </p>
            <Button size="sm" onclick={() => (store.viewing = null)}>Back to draft</Button>
            <Button size="sm" variant="primary" loading={busy} onclick={restore}>Restore to draft</Button>
          </div>
        {/if}
        <div class="canvas"><Canvas compact={phone} onedit={editSelected} /></div>
      </main>

      {#if phone}
        {#if sheet === "inspector"}
          <aside class="panel inspector" aria-label="Properties">
            <div class="scroll">
              <Inspector onshortcuts={() => (shortcuts = true)} onclose={() => (sheet = null)} />
            </div>
          </aside>
        {/if}
      {:else if store.inspector && !(overlay && !store.selection)}
        <aside class="inspector" aria-label="Properties">
          <div class="scroll">
            <Inspector
              onshortcuts={() => (shortcuts = true)}
              onclose={overlay ? () => store.select(null) : undefined}
            />
          </div>
        </aside>
      {/if}
    </div>
    {#if phone}
      {#if store.selection && !sheet}
        <div class="quick" role="toolbar" aria-label="Selected element">
          <span class="truncate grow">{store.labelOf(store.selectedId!)}</span>
          <IconButton icon="arrow-up" label="Move up" onclick={() => store.step(-1)} />
          <IconButton icon="arrow-down" label="Move down" onclick={() => store.step(1)} />
          <IconButton icon="trash" danger label="Delete" onclick={() => store.remove()} />
          <Button variant="primary" onclick={openSheet}>Edit</Button>
        </div>
      {/if}
      <nav class="bottom" aria-label="Panels">
        {#each PANELS as p (p.id)}
          <button type="button" aria-pressed={sheet === p.id} onclick={() => show(p.id)}>
            <Icon name={p.icon} size={20} /><span>{p.label}</span>
          </button>
        {/each}
      </nav>
    {/if}
  {/if}

  <p class="sr-only" role="status" aria-live="polite">{store.announcement}</p>
</div>

{#if active}
  <div
    class={["ghost", active.zone && !active.drop && "idle"]}
    style:left="{active.x}px"
    style:top="{active.y}px"
  >
    <Icon name={active.icon} />{active.label}
  </div>
{/if}

{#if loaded}
  <PublishDialog bind:open={publishing} />
  <ShortcutsDialog bind:open={shortcuts} />
  {#if previewing}<FullPreview onclose={() => (previewing = false)} />{/if}
{/if}

<style>
  .editor {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    height: 100dvh;
    overflow: hidden;
    background: var(--surface);
  }
  .editor.phone {
    grid-template-rows: auto minmax(0, 1fr) auto auto;
  }
  .topbar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: var(--sp-3);
    min-height: 52px;
    padding: 0 var(--sp-3) 0 var(--sp-2);
    border-bottom: 1px solid var(--border);
  }
  .phone .topbar {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--sp-1);
  }
  .side,
  .middle {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .end {
    justify-content: flex-end;
  }
  .phone .end {
    gap: 2px;
  }
  .live {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius);
    color: var(--text-2);
  }
  .live:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  h1 {
    font-size: var(--fs-md);
    letter-spacing: 0;
  }
  .message {
    padding: var(--sp-6);
    max-width: 720px;
  }
  .workspace {
    position: relative;
    display: flex;
    min-height: 0;
  }
  .rail {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 64px;
    padding: var(--sp-2) 6px;
    border-right: 1px solid var(--border);
  }
  .rail button,
  .bottom button {
    display: grid;
    justify-items: center;
    gap: 3px;
    padding: 8px 0 6px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: var(--text-2);
    font-size: 11px;
    font-weight: 550;
    line-height: 1.2;
    cursor: pointer;
    transition: background-color var(--ease);
  }
  .rail button:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .rail button[aria-pressed="true"],
  .bottom button[aria-pressed="true"] {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .panel,
  .inspector {
    flex: none;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--surface);
  }
  .panel {
    width: 292px;
    border-right: 1px solid var(--border);
  }
  .inspector {
    width: 316px;
    border-left: 1px solid var(--border);
  }
  .panel > header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 44px;
    padding: 0 var(--sp-2) 0 var(--sp-4);
    border-bottom: 1px solid var(--border);
  }
  .panel h2 {
    font-size: var(--fs-md);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  .narrow:not(.phone) .panel {
    position: absolute;
    z-index: 6;
    top: 0;
    bottom: 0;
    left: 64px;
    box-shadow: var(--shadow-pop);
  }
  .overlay:not(.phone) .inspector {
    position: absolute;
    z-index: 5;
    top: 0;
    bottom: 0;
    right: 0;
    width: 300px;
    box-shadow: var(--shadow-pop);
  }
  .center {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .canvas {
    flex: 1;
    min-height: 0;
  }
  .notice {
    padding: var(--sp-2) var(--sp-3);
    border-bottom: 1px solid var(--border);
  }
  .viewing {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-4);
    background: var(--accent-soft);
    border-bottom: 1px solid var(--border);
  }
  .viewing p {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--sp-2);
    flex: 1;
  }
  .phone {
    --sheet: min(62dvh, 560px);
  }
  .phone .workspace:has(> .panel) .center {
    margin-bottom: calc(var(--sheet) - var(--radius-lg));
  }
  .phone .panel {
    position: absolute;
    z-index: 6;
    inset: auto 0 0;
    width: auto;
    height: var(--sheet);
    border: 0;
    border-top: 1px solid var(--border-strong);
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    box-shadow: var(--shadow-pop);
    animation: up 200ms cubic-bezier(0.2, 0, 0, 1);
  }
  @keyframes up {
    from {
      transform: translateY(24px);
    }
  }
  .quick {
    grid-row: 3;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 6px var(--sp-3);
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
    font-weight: 550;
  }
  .bottom {
    grid-row: 4;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 2px;
    padding: 4px 6px max(4px, env(safe-area-inset-bottom));
    border-top: 1px solid var(--border);
  }
  .ghost {
    position: fixed;
    z-index: 100;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 240px;
    height: 32px;
    padding: 0 12px;
    margin: 10px 0 0 10px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--on-accent);
    font-size: var(--fs-sm);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    box-shadow: var(--shadow-pop);
    pointer-events: none;
  }
  .ghost.idle {
    background: var(--text-2);
    color: var(--surface);
  }
</style>
