import { blockLabel } from "../model/catalog";
import type { Rect, SectionBox } from "../model/geometry";
import type { Layout } from "../model/types";
import { morph } from "./morph";

/**
 * Editor-only styles inside the canvas document. The canvas is as tall as its content and scrolls in the
 * dashboard, so viewport heights must not feed back into the content height.
 */
const CANVAS_CSS = `
html, body { min-height: 0 !important; height: auto !important; overflow: hidden !important; }
[data-ed-empty] { display: block !important; box-sizing: border-box; min-height: 44px; padding: 12px 16px;
  border: 1px dashed color-mix(in srgb, currentColor 35%, transparent); border-radius: 6px; opacity: .75; }
[data-ed-empty]::before { content: attr(data-ed-empty); font: 500 13px/1.4 system-ui, sans-serif; }
[data-ed-empty] > * { display: none !important; }
[data-ed-editing] > * { visibility: hidden; }
[data-ed-new] { min-height: 56px; border-radius: 6px; background: color-mix(in srgb, currentColor 8%, transparent); }
`;

const quote = (id: string) => CSS.escape(id);

/** The canvas document: accepts rendered HTML and reports where every element is. */
export class Frame {
  #iframe: HTMLIFrameElement;
  #loaded = false;
  /** Layout of the last server render. */
  #rendered: Layout | null = null;

  constructor(iframe: HTMLIFrameElement) {
    this.#iframe = iframe;
  }

  get doc(): Document | null {
    return this.#loaded ? this.#iframe.contentDocument : null;
  }

  /** Shows a render. The first one loads the document, later ones update it in place. */
  async show(html: string, layout: Layout): Promise<void> {
    const parsed = new DOMParser().parseFromString(html, "text/html");
    const style = parsed.createElement("style");
    style.textContent = CANVAS_CSS;
    parsed.head.append(style);
    if (!this.#loaded) {
      await new Promise<void>((resolve) => {
        this.#iframe.addEventListener("load", () => resolve(), { once: true });
        this.#iframe.srcdoc = `<!doctype html>${parsed.documentElement.outerHTML}`;
      });
      this.#loaded = true;
    } else {
      const doc = this.#iframe.contentDocument;
      if (!doc) return;
      morph(doc.documentElement, parsed.documentElement);
    }
    this.#rendered = layout;
    this.#mark(layout);
  }

  element(kind: "section" | "column" | "block", id: string): HTMLElement | null {
    return this.doc?.querySelector<HTMLElement>(`[data-${kind}="${quote(id)}"]`) ?? null;
  }

  /**
   * Applies what is cheap and certain before the server answers: order, moves, removals, heading text,
   * column widths, spacing and theme values. New blocks get a placeholder until they are rendered.
   */
  reconcile(layout: Layout): void {
    const doc = this.doc;
    if (!doc) return;
    const ids = {
      section: new Set(layout.sections.map((s) => s.id)),
      column: new Set(layout.sections.flatMap((s) => s.columns.map((c) => c.id))),
      block: new Set(layout.sections.flatMap((s) => s.columns.flatMap((c) => c.blocks.map((b) => b.id)))),
    };
    const make = (kind: "section" | "column" | "block", id: string) => {
      const like = kind === "block" ? null : doc.querySelector(`[data-${kind}]`);
      const element = (like?.cloneNode(false) as HTMLElement | null) ?? doc.createElement("div");
      element.setAttribute(`data-${kind}`, id);
      if (kind === "block") element.setAttribute("data-ed-new", "");
      return element;
    };
    let after: Element | null = null;
    const main = doc.querySelector("[data-section]")?.parentElement ?? doc.querySelector("main") ?? doc.body;
    for (const section of layout.sections) {
      const own = this.element("section", section.id) ?? make("section", section.id);
      if (!this.#follows(own, after)) put(main, own, after, "[data-section]");
      after = own;
      const row = own.querySelector("[data-column]")?.parentElement ?? own;
      let previous: Element | null = null;
      for (const column of section.columns) {
        const cell = this.element("column", column.id) ?? make("column", column.id);
        put(row, cell, previous, "[data-column]");
        cell.style.gridColumn = `span ${column.span}`;
        previous = cell;
        let above: Element | null = null;
        for (const block of column.blocks) {
          const element = this.element("block", block.id) ?? make("block", block.id);
          put(cell, element, above, "[data-block]");
          above = element;
          if (block.type === "heading" && block.props.text) {
            const title = element.querySelector("h1,h2,h3,h4");
            if (title && title.textContent !== block.props.text) title.textContent = block.props.text;
          }
        }
      }
    }
    for (const kind of ["block", "column", "section"] as const)
      for (const element of doc.querySelectorAll(`[data-${kind}]`))
        if (!ids[kind].has(element.getAttribute(`data-${kind}`)!)) element.remove();
    this.#restyle(layout);
    this.#mark(layout);
  }

  /**
   * True when `section` already comes right after `after` in the document. The renderer keeps the header
   * and footer sections outside `<main>`, so neighbours need not be siblings.
   */
  #follows(section: Element, after: Element | null): boolean {
    const all = [...this.doc!.querySelectorAll("[data-section]")];
    const at = all.indexOf(section);
    return at >= 0 && at === (after ? all.indexOf(after) + 1 : 0);
  }

  /** Inline values last until the next render, which has no style attributes. */
  #restyle(layout: Layout): void {
    const before = this.#rendered;
    const root = this.doc?.documentElement;
    if (!before || !root) return;
    const { theme } = layout;
    const old = before.theme;
    const palette = theme.mode === "dark" ? theme.colors_dark : theme.colors;
    const previous = old.mode === "dark" ? old.colors_dark : old.colors;
    const set = (name: string, value: string, was: string) => {
      if (value !== was) root.style.setProperty(`--${name}`, value);
      else root.style.removeProperty(`--${name}`);
    };
    set("size", `${theme.font_size}px`, `${old.font_size}px`);
    set("width", `${theme.width}px`, `${old.width}px`);
    set("r", `${theme.radius}px`, `${old.radius}px`);
    set("r-s", `${Math.round(theme.radius * 0.75)}px`, `${Math.round(old.radius * 0.75)}px`);
    set("bg", palette.background, previous.background);
    for (const name of ["surface", "text", "muted", "border", "accent"] as const)
      set(name, palette[name], previous[name]);

    const styles = (l: Layout) =>
      new Map([
        ...l.sections.map((s) => [s.id, s.style] as const),
        ...l.sections.flatMap((s) => s.columns.flatMap((c) => c.blocks.map((b) => [b.id, b.style] as const))),
      ]);
    const was = styles(before);
    for (const [id, style] of styles(layout)) {
      const last = was.get(id);
      if (!last || last === style) continue;
      const element = this.element("block", id) ?? this.element("section", id);
      if (!element) continue;
      if (style.margin_bottom !== last.margin_bottom) element.style.marginBottom = `${style.margin_bottom}px`;
      const padded = style.padding_y > 0 || style.padding_x > 0;
      if (padded && (style.padding_y !== last.padding_y || style.padding_x !== last.padding_x))
        element.style.padding = `${style.padding_y}px min(${style.padding_x}px, 5.5vw)`;
    }
  }

  /** Blocks that render nothing still need something to select and drop next to. */
  #mark(layout: Layout): void {
    const doc = this.doc;
    if (!doc) return;
    for (const section of layout.sections)
      for (const column of section.columns) {
        const cell = this.element("column", column.id);
        if (!cell) continue;
        let above: Element | null = null;
        for (const block of column.blocks) {
          let element = this.element("block", block.id);
          if (!element) {
            element = doc.createElement("div");
            element.setAttribute("data-block", block.id);
            put(cell, element, above, "[data-block]");
          }
          above = element;
          if (element.hasAttribute("data-ed-new")) continue;
          element.removeAttribute("data-ed-empty");
          const hidden = this.#iframe.contentWindow?.getComputedStyle(element).display === "none";
          const bare = element.offsetHeight < 8 && block.type !== "separator";
          if (!hidden && bare) element.setAttribute("data-ed-empty", blockLabel(block));
        }
      }
  }

  /** Content height in canvas pixels. */
  height(): number {
    const doc = this.doc;
    return doc ? Math.ceil(doc.documentElement.getBoundingClientRect().height) : 0;
  }

  /** Boxes of everything visible, multiplied by `zoom` to match the overlay. */
  measure(layout: Layout, zoom: number): SectionBox[] {
    const boxes: SectionBox[] = [];
    const rectOf = (element: Element): Rect | null => {
      const r = element.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) return null;
      return { left: r.left * zoom, top: r.top * zoom, right: r.right * zoom, bottom: r.bottom * zoom };
    };
    for (const section of layout.sections) {
      const element = this.element("section", section.id);
      const rect = element && rectOf(element);
      if (!rect) continue;
      const box: SectionBox = { id: section.id, rect, columns: [] };
      for (const column of section.columns) {
        const cell = this.element("column", column.id);
        const cellRect = cell && rectOf(cell);
        if (!cellRect) continue;
        box.columns.push({
          id: column.id,
          rect: cellRect,
          blocks: column.blocks.flatMap((b) => {
            const own = this.element("block", b.id);
            const r = own && rectOf(own);
            return r ? [{ id: b.id, rect: r }] : [];
          }),
        });
      }
      boxes.push(box);
    }
    return boxes;
  }
}

/** Puts `element` right after `after`, or before the first sibling matching `peers`; no-op when there. */
function put(parent: Element, element: Element, after: Element | null, peers: string): void {
  const next = after
    ? after.nextElementSibling
    : ([...parent.children].find((c) => c.matches(peers)) ?? parent.firstElementChild);
  if (next === element && element.parentElement === parent) return;
  if (after) after.after(element);
  else parent.insertBefore(element, next);
}
