<script lang="ts">
  import { onMount, tick } from "svelte";
  import { IconButton } from "../../ui";
  import type { Block } from "../model/types";
  import { useEditor } from "../store.svelte";
  import type { Frame } from "./frame";
  import { toggleList, toggleWrap, insertLink, type TextEdit } from "./markdown";

  interface Props {
    frame: Frame;
    block: Block;
    zoom: number;
    /** Changes when a render replaced the text underneath. */
    revision: number;
    onmeasure: () => void;
    ondone: () => void;
  }
  let { frame, block, zoom, revision, onmeasure, ondone }: Props = $props();
  const store = useEditor();

  let area = $state<HTMLTextAreaElement>();
  let box = $state({ left: 0, top: 0, width: 200 });
  let look = $state("");
  const value = $derived(
    block.type === "heading" ? block.props.text : block.type === "text" ? block.props.markdown : "",
  );

  /** The element whose text is replaced by the field, and whose typography the field copies. */
  function source(): HTMLElement | null {
    const element = frame.element("block", block.id);
    if (!element) return null;
    if (block.type === "heading") return element.querySelector("h1,h2,h3,h4") ?? element;
    return element.querySelector<HTMLElement>("p")?.parentElement ?? element;
  }

  function sync() {
    const element = frame.element("block", block.id);
    const text = source();
    if (!element || !text || !area) return;
    const s = text.ownerDocument.defaultView!.getComputedStyle(text);
    look = [
      `font:${s.fontStyle} ${s.fontWeight} ${s.fontSize}/${s.lineHeight} ${s.fontFamily}`,
      `letter-spacing:${s.letterSpacing}`,
      `color:${s.color}`,
      `caret-color:${s.color}`,
      `text-align:${s.textAlign}`,
    ].join(";");
    const r = text.getBoundingClientRect();
    const pad = [s.paddingLeft, s.paddingRight].map(parseFloat) as [number, number];
    box = { left: r.left + pad[0], top: r.top + parseFloat(s.paddingTop), width: r.width - pad[0] - pad[1] };
    element.setAttribute("data-ed-editing", "");
    area.style.height = "0";
    const height = area.scrollHeight;
    area.style.height = `${height}px`;
    // The page makes room for the field, which may be taller than the rendered text.
    const chrome = element.getBoundingClientRect().height - r.height;
    element.style.minHeight = `${height + Math.max(0, chrome)}px`;
    onmeasure();
  }

  onMount(() => {
    void tick().then(() => {
      sync();
      area?.focus({ preventScroll: true });
      if (block.type === "heading") area?.select();
      else area?.setSelectionRange(value.length, value.length);
    });
  });
  $effect(() => {
    void [value, revision, zoom];
    void tick().then(sync);
  });

  function write(text: string) {
    if (block.type === "heading") store.props(block.id, { text: text.replace(/\s*\n\s*/g, " ") });
    else store.props(block.id, { markdown: text });
  }
  function apply(edit: (value: string, start: number, end: number) => TextEdit) {
    if (!area) return;
    const next = edit(area.value, area.selectionStart, area.selectionEnd);
    write(next.value);
    void tick().then(() => {
      area?.focus({ preventScroll: true });
      area?.setSelectionRange(next.start, next.end);
    });
  }
  function keydown(event: KeyboardEvent) {
    event.stopPropagation();
    const command = event.ctrlKey || event.metaKey;
    if (event.key === "Escape" || (event.key === "Enter" && (block.type === "heading" || command))) {
      event.preventDefault();
      ondone();
    } else if (block.type === "text" && command && event.key === "b") {
      event.preventDefault();
      apply((v, a, b) => toggleWrap(v, a, b, "**"));
    } else if (block.type === "text" && command && event.key === "i") {
      event.preventDefault();
      apply((v, a, b) => toggleWrap(v, a, b, "*"));
    } else if (block.type === "text" && command && event.key === "k") {
      event.preventDefault();
      apply(insertLink);
    }
  }
</script>

<div
  class="inline"
  style:left="{box.left * zoom}px"
  style:top="{box.top * zoom}px"
  onfocusout={(event) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null) && store.editing === block.id) {
      store.editing = null;
      store.seal();
    }
  }}
>
  {#if block.type === "text"}
    <div class="format" role="toolbar" aria-label="Text formatting">
      <button
        type="button"
        class="b"
        aria-label="Bold"
        onclick={() => apply((v, a, b) => toggleWrap(v, a, b, "**"))}
      >
        B
      </button>
      <button
        type="button"
        class="i"
        aria-label="Italic"
        onclick={() => apply((v, a, b) => toggleWrap(v, a, b, "*"))}
      >
        I
      </button>
      <IconButton size="sm" icon="link" label="Link (Ctrl+K)" onclick={() => apply(insertLink)} />
      <IconButton size="sm" icon="menu" label="Bulleted list" onclick={() => apply(toggleList)} />
      <IconButton
        size="sm"
        icon="code"
        label="Code"
        onclick={() => apply((v, a, b) => toggleWrap(v, a, b, "`"))}
      />
      <span class="hint">Markdown</span>
      <IconButton size="sm" icon="check" label="Done (Esc)" onclick={ondone} />
    </div>
  {/if}
  <textarea
    bind:this={area}
    rows="1"
    aria-label={block.type === "heading" ? "Heading text" : "Text in Markdown"}
    style="{look};width:{box.width}px;transform:scale({zoom})"
    {value}
    oninput={(event) => write(event.currentTarget.value)}
    onkeydown={keydown}></textarea>
</div>

<style>
  .inline {
    position: absolute;
    z-index: 5;
  }
  textarea {
    display: block;
    margin: 0;
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    resize: none;
    overflow: hidden;
    transform-origin: 0 0;
    overflow-wrap: break-word;
  }
  .format {
    position: absolute;
    bottom: calc(100% + 10px);
    left: -4px;
    display: flex;
    align-items: center;
    height: 32px;
    padding: 1px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    white-space: nowrap;
  }
  .format button:not(:global(.icon-btn)) {
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    cursor: pointer;
  }
  .format button:hover {
    background: var(--surface-hover);
  }
  .b {
    font-weight: 750;
  }
  .i {
    font-style: italic;
  }
  .hint {
    padding: 0 8px;
    margin-left: 4px;
    border-left: 1px solid var(--border);
    font-size: var(--fs-xs);
    color: var(--text-3);
  }
</style>
