import { getContext, setContext } from "svelte";
import type { IconName } from "../ui/icons";
import type { SectionTemplate } from "./model/catalog";
import { autoScroll as scrollSpeed, type Drop, type Point } from "./model/geometry";
import { findSection, isNoopMove, type BlockTarget } from "./model/ops";
import type { Block } from "./model/types";
import type { EditorStore } from "./store.svelte";

export type Payload =
  | { kind: "block"; id: string }
  | { kind: "section"; id: string }
  | { kind: "new-block"; create: () => Block }
  | { kind: "new-section"; template: SectionTemplate };

export type AnyDrop = Drop<BlockTarget> | Drop<{ index: number }>;

export interface DropZone {
  id: "canvas" | "layers";
  element: HTMLElement;
  /** The part of the zone that scrolls while a drag is near its edges. */
  scroller: HTMLElement;
  /** Drop for a pointer position in client coordinates. */
  resolve: (point: Point, sections: boolean) => AnyDrop | null;
}

interface Active {
  payload: Payload;
  label: string;
  icon: IconName;
  x: number;
  y: number;
  zone: DropZone["id"] | null;
  drop: AnyDrop | null;
}

interface Start {
  payload: Payload;
  label: string;
  icon: IconName;
}

const THRESHOLD = 5;
const HOLD_MS = 260;
const draggingSection = (p: Payload) => p.kind === "section" || p.kind === "new-section";

/** Pointer-driven drag and drop shared by the library, the canvas and the layers list. */
export class DragController {
  active = $state.raw<Active | null>(null);
  readonly #store: EditorStore;
  readonly #zones = new Set<DropZone>();
  #frame = 0;
  #cleanup: (() => void) | null = null;

  constructor(store: EditorStore) {
    this.#store = store;
  }

  zone(zone: DropZone): () => void {
    this.#zones.add(zone);
    return () => this.#zones.delete(zone);
  }

  /**
   * Call from `pointerdown`. A mouse drag starts after a few pixels, so a click stays a click; a touch
   * drag starts after a short hold unless `immediate`, so swiping still scrolls.
   */
  arm(event: PointerEvent, start: Start, immediate = false): void {
    if (event.button !== 0 || this.active) return;
    this.#cleanup?.();
    const origin = { x: event.clientX, y: event.clientY };
    const touch = event.pointerType === "touch";
    const abort = new AbortController();
    const { signal } = abort;
    let last = origin;
    let hold: ReturnType<typeof setTimeout> | undefined;

    const begin = () => {
      clearTimeout(hold);
      this.#store.editing = null;
      this.active = { ...start, ...last, zone: null, drop: null };
      document.documentElement.style.cursor = "grabbing";
      this.#tick();
      this.#update(last);
    };
    const finish = (drop: boolean) => {
      const active = this.active;
      this.#end();
      if (!active) return;
      // The click that follows a drag must not select or insert anything.
      const swallow = (e: Event) => {
        e.stopPropagation();
        e.preventDefault();
      };
      addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => removeEventListener("click", swallow, true), 0);
      if (drop) this.#drop(active);
      else this.#store.say("Drag cancelled");
    };

    this.#cleanup = () => {
      clearTimeout(hold);
      abort.abort();
    };
    if (touch && !immediate) hold = setTimeout(begin, HOLD_MS);

    const same = (e: PointerEvent) => e.pointerId === event.pointerId;
    addEventListener(
      "pointermove",
      (e) => {
        if (!same(e)) return;
        last = { x: e.clientX, y: e.clientY };
        if (this.active) this.#update(last);
        else if (Math.hypot(last.x - origin.x, last.y - origin.y) > THRESHOLD) {
          if (touch && !immediate) this.#end();
          else begin();
        }
      },
      { signal },
    );
    addEventListener("pointerup", (e) => same(e) && finish(true), { signal });
    addEventListener("pointercancel", (e) => same(e) && finish(false), { signal });
    addEventListener("blur", () => finish(false), { signal });
    addEventListener(
      "keydown",
      (e) => {
        if (!this.active) return;
        e.preventDefault();
        e.stopPropagation();
        if (e.key === "Escape") finish(false);
      },
      { signal, capture: true },
    );
    // Scrolling must stop once a touch drag has begun.
    addEventListener("touchmove", (e) => this.active && e.preventDefault(), { signal, passive: false });
    addEventListener("contextmenu", (e) => touch && e.preventDefault(), { signal });
  }

  #end(): void {
    this.#cleanup?.();
    this.#cleanup = null;
    cancelAnimationFrame(this.#frame);
    document.documentElement.style.cursor = "";
    this.active = null;
  }
  cancel = (): void => this.#end();

  #zoneAt(point: Point): DropZone | null {
    const hit = document.elementFromPoint(point.x, point.y);
    for (const zone of this.#zones) if (hit && zone.element.contains(hit)) return zone;
    return null;
  }

  #update(point: Point): void {
    const active = this.active;
    if (!active) return;
    const zone = this.#zoneAt(point);
    let drop = zone?.resolve(point, draggingSection(active.payload)) ?? null;
    if (drop && this.#noop(active.payload, drop)) drop = null;
    this.active = { ...active, ...point, zone: zone?.id ?? null, drop };
  }

  /** A position that changes nothing shows no indicator. */
  #noop(payload: Payload, { target }: AnyDrop): boolean {
    const { layout } = this.#store;
    if (payload.kind === "block") return "kind" in target && isNoopMove(layout, payload.id, target);
    if (payload.kind !== "section") return false;
    const at = findSection(layout, payload.id)?.index ?? -1;
    return target.index === at || target.index === at + 1;
  }

  #tick = (): void => {
    const active = this.active;
    if (!active) return;
    for (const zone of this.#zones) {
      const r = zone.scroller.getBoundingClientRect();
      if (active.x < r.left || active.x > r.right) continue;
      const speed = scrollSpeed(active.y, r.top, r.bottom);
      if (speed === 0) continue;
      const before = zone.scroller.scrollTop;
      zone.scroller.scrollTop += speed;
      if (zone.scroller.scrollTop !== before) this.#update(active);
    }
    this.#frame = requestAnimationFrame(this.#tick);
  };

  #drop({ payload, drop }: Active): void {
    if (!drop) return;
    const { target } = drop;
    const store = this.#store;
    if (payload.kind === "section") store.moveSection(payload.id, target.index);
    else if (payload.kind === "new-section") store.insertTemplate(payload.template, target.index);
    else if ("kind" in target) {
      if (payload.kind === "block") store.moveBlock(payload.id, target);
      else store.insertBlock(payload.create(), target);
    }
  }
}

const KEY = Symbol("drag");
export const provideDrag = (drag: DragController): DragController => setContext(KEY, drag);
export const useDrag = (): DragController => getContext<DragController>(KEY);
