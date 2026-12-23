<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { api } from "../../lib/api";
  import { Button, Icon, IconButton } from "../../ui";
  import { useDrag } from "../dnd.svelte";
  import { BLOCKS, TEMPLATES, sectionLabel } from "../model/catalog";
  import * as geo from "../model/geometry";
  import type { BlockTarget } from "../model/ops";
  import type { Layout } from "../model/types";
  import { DEVICE_WIDTH, useEditor } from "../store.svelte";
  import { Frame } from "./frame";
  import InlineEditor from "./InlineEditor.svelte";
  import { RenderQueue } from "./render-queue";

  interface Props {
    /** Phones show no hover tools and open the inspector on request. */
    compact: boolean;
    onedit: () => void;
  }
  let { compact, onedit }: Props = $props();

  const store = useEditor();
  const drag = useDrag();

  let viewport = $state<HTMLElement>();
  let surface = $state<HTMLElement>();
  let iframe = $state<HTMLIFrameElement>();
  let frame = $state.raw<Frame>();
  let ready = $state(false);
  /** Counts renders shown. */
  let revision = $state(0);
  let contentHeight = $state(0);
  let room = $state(0);
  let scrollTop = $state(0);
  let focused = $state(false);
  let resizing = $state<{ divider: number; pair: number }>();

  const margin = $derived(compact ? 0 : 24);
  const deviceWidth = $derived(store.device === "desktop" ? store.desktopWidth : DEVICE_WIDTH[store.device]);
  const zoom = $derived(store.zoom === "fit" ? geo.fitZoom(room - 2 * margin, deviceWidth) : store.zoom);
  const shown = $derived(store.viewing?.layout ?? store.layout);
  const readonly = $derived(store.viewing !== null);
  const empty = $derived(!readonly && store.layout.sections.length === 0);
  /** Page pixels; an empty page keeps room for the invitation to start. */
  const pageHeight = $derived(Math.max(contentHeight, (empty ? 320 : 160) / zoom));
  const page = $derived<geo.Rect>({
    left: 0,
    top: 0,
    right: deviceWidth * zoom,
    bottom: contentHeight * zoom,
  });
  const forced = $derived<Layout>({
    ...shown,
    theme: {
      ...shown.theme,
      mode: shown.theme.mode === "auto" ? store.scheme : shown.theme.mode,
    },
  });

  const queue = new RenderQueue<Layout>({
    render: (layout, signal) => api.post<string>(`${store.path}/preview`, { layout }, { as: "text", signal }),
    onHtml: async (html, layout) => {
      store.previewError = "";
      await frame?.show(html, layout);
      ready = true;
      revision++;
      settle();
    },
    onError: (error) => (store.previewError = (error as Error).message),
  });

  function measure() {
    if (!frame?.doc) return;
    contentHeight = frame.height();
    store.boxes = frame.measure(shown, zoom);
  }
  /** Reapplies what a render does not know about, then measures. */
  function settle() {
    const doc = frame?.doc;
    if (!doc) return;
    for (const old of doc.querySelectorAll<HTMLElement>("[data-ed-editing]"))
      if (old.dataset.block !== store.editing) {
        old.removeAttribute("data-ed-editing");
        old.style.removeProperty("min-height");
      }
    measure();
  }

  onMount(() => {
    frame = new Frame(iframe!);
    const observer = new ResizeObserver(() => (room = viewport!.clientWidth));
    observer.observe(viewport!);
    const leave = drag.zone({
      id: "canvas",
      element: viewport!,
      scroller: viewport!,
      resolve: (client, sections) => {
        const p = local(client);
        return sections ? geo.sectionDrop(store.boxes, p, page) : geo.blockDrop(store.boxes, p, page);
      },
    });
    store.reveal = reveal;
    return () => {
      observer.disconnect();
      leave();
      queue.stop();
    };
  });

  $effect(() => {
    if (!frame) return;
    queue.request(forced);
    untrack(() => {
      if (!frame?.doc) return;
      frame.reconcile(forced);
      settle();
    });
  });
  $effect(() => {
    void [zoom, deviceWidth];
    if (ready) void tick().then(measure);
  });
  // Images and fonts change the height after a render.
  $effect(() => {
    if (!ready || !frame?.doc) return;
    const observer = new ResizeObserver(measure);
    observer.observe(frame.doc.documentElement);
    return () => observer.disconnect();
  });
  $effect(() => {
    void store.editing;
    untrack(settle);
  });

  function local(client: geo.Point): geo.Point {
    const r = surface!.getBoundingClientRect();
    return { x: client.x - r.left, y: client.y - r.top };
  }

  const boxOf = (id: string | null): geo.Rect | null => {
    if (!id) return null;
    for (const section of store.boxes) {
      if (section.id === id) return section.rect;
      for (const column of section.columns)
        for (const block of column.blocks) if (block.id === id) return block.rect;
    }
    return null;
  };

  async function reveal(id: string) {
    await tick();
    const rect = boxOf(id);
    if (!rect || !viewport) return;
    const top = rect.top + surface!.offsetTop;
    const bottom = rect.bottom + surface!.offsetTop;
    const view = viewport.clientHeight;
    if (top - 56 >= viewport.scrollTop && bottom <= viewport.scrollTop + view) return;
    const target = geo.height(rect) > view - 120 ? top - 72 : (top + bottom) / 2 - view / 2;
    const smooth = !matchMedia("(prefers-reduced-motion: reduce)").matches;
    viewport.scrollTo({ top: target, behavior: smooth ? "smooth" : "auto" });
  }

  const selection = $derived(readonly ? null : store.selection);
  const selectedRect = $derived(boxOf(selection ? store.selectedId : null));
  const hovered = $derived.by(() => {
    if (readonly || drag.active || resizing || !store.hover) return null;
    // The pointer may still rest where something was deleted.
    return store.labelOf(store.hover.id) ? store.hover : null;
  });
  const hoverRect = $derived(hovered && hovered.id !== store.selectedId ? boxOf(hovered.id) : null);
  const section = $derived(selection?.section ?? null);
  const sectionBox = $derived(store.boxes.find((s) => s.id === section?.id) ?? null);
  const split = $derived(sectionBox !== null && geo.sideBySide(sectionBox.columns));
  const hoverSection = $derived.by(() => {
    if (!hovered) return null;
    const box = store.boxes.find(
      (s) => s.id === hovered.id || s.columns.some((c) => c.blocks.some((b) => b.id === hovered.id)),
    );
    const index = store.layout.sections.findIndex((s) => s.id === box?.id);
    return box && index >= 0
      ? { box, index, name: sectionLabel(store.layout.sections[index]!, index) }
      : null;
  });
  const drop = $derived(drag.active?.zone === "canvas" ? drag.active.drop : null);
  const BAR = 32;
  /** The toolbar sits above the element, stays in view while scrolling and never leaves the page. */
  const bar = $derived.by(() => {
    if (!selectedRect || !surface) return null;
    const above = selectedRect.top - BAR - 4;
    const visibleTop = scrollTop - surface.offsetTop + 8;
    const top = Math.min(
      Math.max(above, visibleTop, -margin + 2),
      Math.max(above, selectedRect.bottom - BAR),
    );
    return { top, left: Math.max(0, selectedRect.left) };
  });
  const insertLine = $derived.by((): geo.Rect | null => {
    const at = store.insertAt;
    if (!at || drag.active) return null;
    if (at.kind === "section") {
      const y = geo.gapY(store.boxes, at.index, page);
      return { left: page.left, right: page.right, top: y, bottom: y };
    }
    if (at.kind !== "slot") return null;
    const column = store.boxes.flatMap((s) => s.columns).find((c) => c.id === at.columnId);
    if (!column) return null;
    if (column.blocks.length === 0) return column.rect;
    const y = geo.gapY(column.blocks, at.index, column.rect);
    return { left: column.rect.left, right: column.rect.right, top: y, bottom: y };
  });

  const css = (r: geo.Rect) =>
    `left:${r.left}px;top:${r.top}px;width:${geo.width(r)}px;height:${geo.height(r)}px`;

  function pointerdown(event: PointerEvent) {
    if (readonly || event.button !== 0) return;
    const hit = geo.hitTest(store.boxes, local({ x: event.clientX, y: event.clientY }));
    if (!hit) return;
    const icon = hit.kind === "block" ? BLOCKS[blockType(hit.id)].icon : "layers";
    drag.arm(event, { payload: hit, label: store.labelOf(hit.id), icon });
  }
  const blockType = (id: string) =>
    store.layout.sections.flatMap((s) => s.columns.flatMap((c) => c.blocks)).find((b) => b.id === id)!.type;

  function click(event: MouseEvent) {
    if (readonly) return;
    const hit = geo.hitTest(store.boxes, local({ x: event.clientX, y: event.clientY }));
    const again = hit !== null && hit.id === store.selectedId;
    store.select(hit?.id ?? null);
    if (hit) store.say(store.describe(hit.id));
    if (again && event.detail === 2) edit();
  }
  function edit() {
    const s = store.selection;
    if (s?.kind === "block" && (s.block.type === "heading" || s.block.type === "text"))
      store.editing = s.block.id;
    else if (s) onedit();
  }
  function finishEditing() {
    store.editing = null;
    store.seal();
    surface?.focus({ preventScroll: true });
  }

  /** Movement within the canvas; shortcuts that work everywhere are handled by the editor. */
  function keydown(event: KeyboardEvent) {
    if (readonly || event.target !== surface || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "ArrowDown") store.walk(1);
    else if (event.key === "ArrowUp") store.walk(-1);
    else if (event.key === "Enter") edit();
    else return;
    event.preventDefault();
  }

  function addAfter() {
    const s = store.selection;
    if (!s) return;
    const target: BlockTarget =
      s.kind === "block"
        ? { kind: "slot", columnId: s.column.id, index: s.index + 1 }
        : { kind: "section", index: s.index + 1 };
    store.insertAt = target;
    store.panel = "add";
  }

  function startResize(event: PointerEvent, divider: number) {
    if (event.button !== 0 || !sectionBox || !section) return;
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const [left, right] = [sectionBox.columns[divider]!.rect, sectionBox.columns[divider + 1]!.rect];
    const pair = section.columns[divider]!.span + section.columns[divider + 1]!.span;
    const id = section.id;
    store.seal();
    resizing = { divider, pair };
    const move = (e: PointerEvent) =>
      store.resizeColumns(id, divider, geo.spanAt(local({ x: e.clientX, y: 0 }).x, left, right, pair));
    const end = () => {
      resizing = undefined;
      store.seal();
      handle.removeEventListener("pointermove", move);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("lostpointercapture", end, { once: true });
  }
  function resizeKey(event: KeyboardEvent, divider: number) {
    const delta = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
    if (!delta || !section) return;
    event.preventDefault();
    event.stopPropagation();
    store.resizeColumns(section.id, divider, section.columns[divider]!.span + delta);
  }
</script>

<div
  class={["viewport", compact && "compact"]}
  bind:this={viewport}
  onscroll={() => (scrollTop = viewport!.scrollTop)}
  style:--margin="{margin}px"
>
  <div class="stage" style:width="{deviceWidth * zoom}px" style:height="{pageHeight * zoom}px">
    <iframe
      bind:this={iframe}
      title="Page preview"
      sandbox="allow-same-origin"
      tabindex="-1"
      aria-hidden="true"
      style:width="{deviceWidth}px"
      style:height="{pageHeight}px"
      style:transform="scale({zoom})"
    ></iframe>
    {#if !ready}
      <div class="loading" role="status">
        {store.previewError || "Loading the page"}
        {#if store.previewError}<Button size="sm" onclick={() => queue.request(forced)}>
            Try again
          </Button>{/if}
      </div>
    {/if}

    <!-- The page itself is an image to assistive technology here; this element announces and moves the
         selection. The layers list offers the same structure as a tree. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class={["surface", readonly && "readonly", drag.active && "dragging"]}
      bind:this={surface}
      role="application"
      aria-label="Page canvas"
      aria-roledescription="canvas"
      aria-describedby="canvas-keys"
      tabindex="0"
      onpointerdown={pointerdown}
      onpointermove={(event) =>
        event.pointerType !== "touch" &&
        (store.hover = geo.hitTest(store.boxes, local({ x: event.clientX, y: event.clientY })))}
      onpointerleave={() => (store.hover = null)}
      onclick={click}
      onkeydown={keydown}
      onfocus={() => (focused = surface!.matches(":focus-visible"))}
      onblur={() => (focused = false)}
    ></div>

    {#if hoverSection && !compact && hoverSection.box.id !== section?.id}
      <div class="outline section" style={css(hoverSection.box.rect)}></div>
      <button
        type="button"
        class="tag section-tag"
        tabindex="-1"
        style:top="{Math.max(hoverSection.box.rect.top, 0)}px"
        style:right="{page.right - hoverSection.box.rect.right}px"
        onpointerenter={() => (store.hover = { kind: "section", id: hoverSection.box.id })}
        onpointerdown={(event) =>
          drag.arm(event, {
            payload: { kind: "section", id: hoverSection.box.id },
            label: hoverSection.name,
            icon: "layers",
          })}
        onclick={() => store.select(hoverSection.box.id)}
      >
        <Icon name="drag" />{hoverSection.name}
      </button>
    {/if}
    {#if hoverRect && hovered?.kind === "block"}
      <div class="outline hover" style={css(hoverRect)}></div>
      <span class="tag" style:left="{hoverRect.left}px" style:top="{hoverRect.top}px">
        {BLOCKS[blockType(hovered.id)].name}
      </span>
    {/if}

    {#if sectionBox && !drag.active && !store.editing}
      {#if split || selection?.kind === "section"}
        {#each sectionBox.columns as column (column.id)}
          <div class="outline column" style={css({ ...column.rect, bottom: sectionBox.rect.bottom })}></div>
        {/each}
      {/if}
      {#if split && section}
        {#each sectionBox.columns.slice(0, -1) as column, i (column.id)}
          {const next = $derived(sectionBox.columns[i + 1]!)}
          {const span = $derived(section.columns[i]?.span ?? 1)}
          {const pair = $derived(span + (section.columns[i + 1]?.span ?? 1))}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
          <div
            class={["divider", resizing?.divider === i && "active"]}
            role="separator"
            aria-orientation="vertical"
            aria-label="Width of column {i + 1}"
            aria-valuenow={span}
            aria-valuemin={1}
            aria-valuemax={pair - 1}
            aria-valuetext="{span} of 12"
            tabindex="0"
            style:left="{(column.rect.right + next.rect.left) / 2}px"
            style:top="{sectionBox.rect.top}px"
            style:height="{geo.height(sectionBox.rect)}px"
            onpointerdown={(event) => startResize(event, i)}
            onkeydown={(event) => resizeKey(event, i)}
          >
            <span class="grip"></span>
            {#if resizing?.divider === i}
              <span class="spans num">{span} / {pair - span}</span>
            {/if}
          </div>
        {/each}
      {/if}
    {/if}

    {#if selectedRect && selection && !drag.active}
      <div class={["outline selected", focused && "focused"]} style={css(selectedRect)}></div>
      {#if bar && !store.editing && !compact}
        <div
          class="bar"
          role="toolbar"
          aria-label="Selected {selection.kind}"
          style:left="{Math.min(bar.left, Math.max(0, page.right - 300))}px"
          style:top="{bar.top}px"
        >
          <button
            type="button"
            class="grab"
            tabindex="-1"
            aria-label="Drag to move"
            onpointerdown={(event) =>
              drag.arm(
                event,
                {
                  payload: { kind: selection.kind, id: store.selectedId! },
                  label: store.labelOf(store.selectedId!),
                  icon: selection.kind === "block" ? BLOCKS[selection.block.type].icon : "layers",
                },
                true,
              )}
          >
            <Icon name="drag" />
            <span>
              {selection.kind === "block"
                ? BLOCKS[selection.block.type].name
                : store.labelOf(selection.section.id)}
            </span>
          </button>
          {#if selection.kind === "block"}
            <IconButton
              size="sm"
              icon="layers"
              label="Select section (Esc)"
              onclick={() => store.selectParent()}
            />
          {/if}
          <IconButton size="sm" icon="arrow-up" label="Move up (Alt+↑)" onclick={() => store.step(-1)} />
          <IconButton size="sm" icon="arrow-down" label="Move down (Alt+↓)" onclick={() => store.step(1)} />
          <IconButton size="sm" icon="copy" label="Duplicate (Ctrl+D)" onclick={() => store.duplicate()} />
          <IconButton size="sm" danger icon="trash" label="Delete (Del)" onclick={() => store.remove()} />
        </div>
        <button
          type="button"
          class="add"
          aria-label={selection.kind === "block" ? "Add a block below" : "Add a section below"}
          style:left="{Math.min(selectedRect.right, page.right - 16)}px"
          style:top="{selectedRect.bottom}px"
          onclick={addAfter}
        >
          <Icon name="plus" />
        </button>
      {/if}
    {/if}

    {#if store.editing && selection?.kind === "block" && frame}
      {#key store.editing}
        <InlineEditor
          {frame}
          {revision}
          block={selection.block}
          {zoom}
          onmeasure={measure}
          ondone={finishEditing}
        />
      {/key}
    {/if}

    {#if insertLine}
      <div class={["drop", "quiet", geo.height(insertLine) > 1 && "area"]} style={css(insertLine)}>
        <span class="drop-label">Adds here</span>
      </div>
    {/if}
    {#if drop}
      <div
        class={["drop", geo.width(drop.line) > 1 && geo.height(drop.line) > 1 && "area"]}
        style={css(drop.line)}
      >
        {#if drop.label}<span class="drop-label">{drop.label}</span>{/if}
      </div>
    {/if}

    {#if ready && empty && !drag.active}
      <div class="start">
        <h2>Start your page</h2>
        <p>Pick a ready-made section or drag a block here.</p>
        <div class="start-actions">
          {#each TEMPLATES.filter( (t) => ["top", "services", "history", "support"].includes(t.id) ) as t (t.id)}
            <Button size="sm" icon="plus" onclick={() => store.insertTemplate(t)}>{t.name}</Button>
          {/each}
        </div>
      </div>
    {/if}
  </div>
  <p id="canvas-keys" class="sr-only">
    Use the up and down arrow keys to select an element, Enter to edit it, Alt with the arrow keys to move it,
    and Delete to remove it. Press question mark for all shortcuts.
  </p>
</div>

<style>
  .viewport {
    position: relative;
    height: 100%;
    overflow: auto;
    overscroll-behavior: contain;
    background: var(--surface-2);
    scrollbar-gutter: stable;
  }
  .stage {
    position: relative;
    margin: calc(var(--margin) + 8px) auto 120px;
    background: var(--surface);
    box-shadow:
      0 1px 2px rgb(19 23 34 / 0.08),
      0 6px 24px rgb(19 23 34 / 0.07);
  }
  .compact .stage {
    margin-top: 0;
    margin-bottom: 96px;
  }
  iframe {
    display: block;
    border: 0;
    transform-origin: 0 0;
    background: transparent;
  }
  .loading {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    align-items: center;
    justify-content: center;
    color: var(--text-2);
  }
  .surface {
    position: absolute;
    inset: 0;
    outline: none;
    cursor: default;
    touch-action: pan-y pinch-zoom;
    user-select: none;
    -webkit-touch-callout: none;
  }
  .surface:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
  }
  .outline {
    position: absolute;
    pointer-events: none;
    border-radius: 2px;
  }
  /* A light line beside the accent keeps outlines visible on any page colour. */
  .hover {
    box-shadow:
      0 0 0 1px var(--accent),
      0 0 0 2px rgb(255 255 255 / 0.55);
  }
  .outline.section {
    outline: 1px dashed color-mix(in srgb, var(--accent) 60%, transparent);
    outline-offset: -1px;
  }
  .column {
    outline: 1px dashed color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .selected {
    box-shadow:
      0 0 0 2px var(--accent),
      0 0 0 3px rgb(255 255 255 / 0.6);
  }
  .selected.focused {
    box-shadow:
      0 0 0 3px var(--accent),
      0 0 0 5px rgb(255 255 255 / 0.75);
  }
  .tag {
    position: absolute;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 6px;
    border: 0;
    border-radius: 2px 2px 0 0;
    background: var(--accent);
    color: var(--on-accent);
    font-size: 11px;
    font-weight: 600;
    line-height: 20px;
    white-space: nowrap;
    pointer-events: none;
    transform: translateY(-100%);
  }
  .section-tag {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    background: var(--surface);
    color: var(--text-2);
    border: 1px solid var(--border-strong);
    border-radius: 0 0 0 4px;
    pointer-events: auto;
    cursor: grab;
    transform: none;
    padding-left: 2px;
  }
  .section-tag:hover {
    color: var(--text);
    background: var(--surface-hover);
  }
  .bar {
    position: absolute;
    z-index: 3;
    display: flex;
    align-items: center;
    height: 32px;
    padding: 1px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
  }
  .grab {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    max-width: 180px;
    padding: 0 8px 0 4px;
    margin-right: 2px;
    border: 0;
    border-right: 1px solid var(--border);
    background: none;
    font-size: var(--fs-sm);
    font-weight: 550;
    white-space: nowrap;
    cursor: grab;
    touch-action: none;
  }
  .grab span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grab :global(svg) {
    color: var(--text-3);
    flex: none;
  }
  .add {
    position: absolute;
    z-index: 2;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 2px solid var(--surface);
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent);
    transform: translate(-50%, -50%);
    cursor: pointer;
  }
  .add:hover {
    background: var(--accent-hover);
  }
  .add::after {
    content: "";
    position: absolute;
    inset: -8px;
  }
  .divider {
    position: absolute;
    z-index: 1;
    width: 16px;
    margin-left: -8px;
    display: grid;
    place-items: center;
    cursor: col-resize;
    touch-action: none;
  }
  .divider:focus-visible {
    outline-offset: -4px;
  }
  .grip {
    width: 6px;
    height: min(40px, 60%);
    border-radius: 3px;
    border: 1px solid var(--surface);
    background: var(--accent);
    transition: height var(--ease);
  }
  .divider:hover .grip,
  .divider.active .grip {
    height: 100%;
  }
  .spans {
    position: absolute;
    top: 8px;
    left: 50%;
    transform: translateX(-50%);
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    background: var(--text);
    color: var(--surface);
    font-size: var(--fs-xs);
    font-weight: 600;
    white-space: nowrap;
  }
  .drop {
    position: absolute;
    z-index: 4;
    pointer-events: none;
    outline: 2px solid var(--accent);
    border-radius: 2px;
    background: var(--accent);
  }
  .drop.area {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .drop.quiet {
    outline-width: 1px;
  }
  .drop-label {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    padding: 3px 8px;
    border-radius: 10px;
    background: var(--accent);
    color: var(--on-accent);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
  .start {
    position: absolute;
    inset: 32px 16px;
    display: grid;
    align-content: center;
    justify-items: center;
    gap: var(--sp-2);
    padding: var(--sp-5);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
    text-align: center;
  }
  .start p {
    color: var(--text-2);
  }
  .start-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--sp-2);
    margin-top: var(--sp-2);
  }
</style>
