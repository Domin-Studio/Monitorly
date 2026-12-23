import type { BlockTarget } from "./ops";
import { MAX_COLUMNS } from "./schema";

/** Pure drop-target geometry. All rectangles share one coordinate space (the canvas overlay). */

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface BlockBox {
  id: string;
  rect: Rect;
}
export interface ColumnBox {
  id: string;
  rect: Rect;
  blocks: BlockBox[];
}
export interface SectionBox {
  id: string;
  rect: Rect;
  columns: ColumnBox[];
}

export interface Point {
  x: number;
  y: number;
}

export interface Drop<T> {
  target: T;
  /** Where to draw the indicator; zero-thickness on one axis for a line. */
  line: Rect;
  label?: string;
}

const EDGE_Y = 10;
const EDGE_X = 28;
/** Narrower sections stack their columns, so a side drop would not look like one. */
const MIN_SPLIT_WIDTH = 420;

export const width = (r: Rect) => r.right - r.left;
export const height = (r: Rect) => r.bottom - r.top;
export const contains = (r: Rect, p: Point) =>
  p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom;

export function distance(r: Rect, p: Point): number {
  const dx = Math.max(r.left - p.x, 0, p.x - r.right);
  const dy = Math.max(r.top - p.y, 0, p.y - r.bottom);
  return Math.hypot(dx, dy);
}

/** Number of boxes whose vertical midpoint lies above `y`: the insertion index. */
export function indexByMidpoint(boxes: { rect: Rect }[], y: number): number {
  let index = 0;
  for (const { rect } of boxes) if (y > (rect.top + rect.bottom) / 2) index++;
  return index;
}

/** Vertical position of the gap before item `index`, halfway between its neighbours. */
export function gapY(boxes: { rect: Rect }[], index: number, bounds: Rect): number {
  const before = boxes[index - 1];
  const after = boxes[index];
  if (before && after) return (before.rect.bottom + after.rect.top) / 2;
  if (after) return Math.max(bounds.top, after.rect.top - 4);
  if (before) return before.rect.bottom + 4;
  return (bounds.top + bounds.bottom) / 2;
}

export const sideBySide = (columns: ColumnBox[]): boolean =>
  columns.length > 1 && columns[1]!.rect.left >= columns[0]!.rect.right - 1;

/** Target for a section being dragged or inserted from the library. */
export function sectionDrop(sections: SectionBox[], p: Point, page: Rect): Drop<{ index: number }> {
  const index = indexByMidpoint(sections, p.y);
  const y = gapY(sections, index, page);
  return {
    target: { index },
    line: { left: page.left, right: page.right, top: y, bottom: y },
  };
}

/**
 * Target for a block. In order: the seam between sections makes a new section, the outer edge of a
 * column makes a new column, anywhere else inserts between blocks of the nearest column.
 */
export function blockDrop(sections: SectionBox[], p: Point, page: Rect): Drop<BlockTarget> {
  const newSection = (index: number): Drop<BlockTarget> => {
    const y = gapY(sections, index, page);
    return {
      target: { kind: "section", index },
      line: { left: page.left, right: page.right, top: y, bottom: y },
      label: "New section",
    };
  };

  const at = sections.findIndex(({ rect }) => p.y < rect.bottom);
  if (at < 0) return newSection(sections.length);
  const section = sections[at]!;
  const { rect } = section;
  const edge = Math.min(EDGE_Y, height(rect) / 6);
  if (p.y < rect.top + edge) return newSection(at);
  if (p.y > rect.bottom - edge) return newSection(at + 1);

  const columnIndex = nearest(section.columns, p);
  const column = section.columns[columnIndex];
  if (!column) return newSection(at + 1);

  const stacked = section.columns.length > 1 && !sideBySide(section.columns);
  if (!stacked && section.columns.length < MAX_COLUMNS && width(rect) >= MIN_SPLIT_WIDTH) {
    const reach = Math.min(EDGE_X, width(column.rect) / 5);
    const side = p.x < column.rect.left + reach ? 0 : p.x > column.rect.right - reach ? 1 : null;
    // An empty column has nothing to sit beside; dropping into it is what is meant.
    if (side !== null && column.blocks.length > 0) {
      const index = columnIndex + side;
      const x = side === 0 ? column.rect.left : column.rect.right;
      const other = section.columns[side === 0 ? columnIndex - 1 : columnIndex + 1];
      const seam = !other ? x : side === 0 ? (x + other.rect.right) / 2 : (x + other.rect.left) / 2;
      return {
        target: { kind: "column", sectionId: section.id, index },
        line: { left: seam, right: seam, top: rect.top, bottom: rect.bottom },
        label: "New column",
      };
    }
  }

  const index = indexByMidpoint(column.blocks, p.y);
  const target: BlockTarget = { kind: "slot", columnId: column.id, index };
  if (column.blocks.length === 0) return { target, line: column.rect };
  const y = gapY(column.blocks, index, column.rect);
  return { target, line: { left: column.rect.left, right: column.rect.right, top: y, bottom: y } };
}

function nearest(boxes: { rect: Rect }[], p: Point): number {
  let best = -1;
  let bestDistance = Infinity;
  for (const [i, box] of boxes.entries()) {
    const d = distance(box.rect, p);
    if (d < bestDistance) {
      best = i;
      bestDistance = d;
    }
  }
  return best;
}

export type Hit = { kind: "block" | "section"; id: string } | null;

/** Element under the pointer: a block when there is one, otherwise its section. */
export function hitTest(sections: SectionBox[], p: Point): Hit {
  for (const section of sections) {
    if (!contains(section.rect, p)) continue;
    for (const column of section.columns)
      for (const block of column.blocks) if (contains(block.rect, p)) return { kind: "block", id: block.id };
    return { kind: "section", id: section.id };
  }
  return null;
}

/** Grid span for the left column of a pair when its divider is dragged to `x`. */
export function spanAt(x: number, left: Rect, right: Rect, pair: number): number {
  const total = right.right - left.left;
  if (total <= 0) return Math.max(1, Math.floor(pair / 2));
  return Math.min(pair - 1, Math.max(1, Math.round(((x - left.left) / total) * pair)));
}

/** Pixels per frame to scroll while dragging near an edge; grows towards the edge. */
export function autoScroll(y: number, top: number, bottom: number, zone = 64, max = 18): number {
  if (y < top + zone) return -Math.ceil(max * Math.min(1, (top + zone - y) / zone));
  if (y > bottom - zone) return Math.ceil(max * Math.min(1, (y - (bottom - zone)) / zone));
  return 0;
}

/** Scale that fits a device width into the available space, never enlarging. */
export const fitZoom = (available: number, device: number): number =>
  Math.min(1, Math.max(0.25, Math.floor((available / device) * 100) / 100));

export interface TreeRow {
  kind: "section" | "column" | "block";
  id: string;
  rect: Rect;
  sectionIndex: number;
  /** Column that receives a block dropped on this row. */
  columnId: string;
  /** Position within the column; 0 for section and column rows. */
  index: number;
}

/** Drop position in the layers tree: before or after the row under the pointer. */
export function treeDrop(
  rows: TreeRow[],
  y: number,
  dragging: "section" | "block",
): Drop<BlockTarget | { index: number }> | null {
  if (rows.length === 0) return null;
  if (dragging === "section") {
    // A section row stands for itself and everything under it.
    const heads = rows.filter((r) => r.kind === "section");
    const groups = heads.map((head) => {
      const own = rows.filter((r) => r.sectionIndex === head.sectionIndex);
      return { rect: { ...head.rect, bottom: own[own.length - 1]!.rect.bottom } };
    });
    const index = indexByMidpoint(groups, y);
    const row = groups[index]?.rect;
    const line = row ? row.top : groups[groups.length - 1]!.rect.bottom;
    const first = heads[0]!.rect;
    return { target: { index }, line: { left: first.left, right: first.right, top: line, bottom: line } };
  }
  const row = rows.find((r) => y < r.rect.bottom) ?? rows[rows.length - 1]!;
  const { rect } = row;
  if (row.kind !== "block")
    return {
      target: { kind: "slot", columnId: row.columnId, index: 0 },
      line: { ...rect, top: rect.bottom },
    };
  const after = y > (rect.top + rect.bottom) / 2;
  const line = after ? rect.bottom : rect.top;
  return {
    target: { kind: "slot", columnId: row.columnId, index: row.index + (after ? 1 : 0) },
    line: { ...rect, top: line, bottom: line },
  };
}
