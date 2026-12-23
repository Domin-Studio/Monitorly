import { GRID, MAX_COLUMNS, createColumn, createSection, fitSpans, newId } from "./schema";
import type { Block, BoxStyle, Column, Layout, PageSettings, Section, Theme } from "./types";

/**
 * Pure operations on a layout. Every function returns a new layout and shares unchanged parts;
 * an operation that does not apply returns the same reference, so callers can detect a no-op.
 */

/** Where a block goes. Indices refer to the layout before the operation. */
export type BlockTarget =
  | { kind: "slot"; columnId: string; index: number }
  | { kind: "column"; sectionId: string; index: number }
  | { kind: "section"; index: number };

export interface BlockLocation {
  section: Section;
  sectionIndex: number;
  column: Column;
  columnIndex: number;
  block: Block;
  index: number;
}

export interface ColumnLocation {
  section: Section;
  sectionIndex: number;
  column: Column;
  columnIndex: number;
}

const clamp = (n: number, min: number, max: number) => Math.min(max, Math.max(min, n));
const insertAt = <T>(items: T[], index: number, item: T): T[] => {
  const at = clamp(index, 0, items.length);
  return [...items.slice(0, at), item, ...items.slice(at)];
};
const removeAt = <T>(items: T[], index: number): T[] => items.filter((_, i) => i !== index);
const replaceAt = <T>(items: T[], index: number, item: T): T[] =>
  items.map((old, i) => (i === index ? item : old));

export function findBlock(layout: Layout, id: string): BlockLocation | null {
  for (const [sectionIndex, section] of layout.sections.entries())
    for (const [columnIndex, column] of section.columns.entries()) {
      const index = column.blocks.findIndex((b) => b.id === id);
      if (index >= 0)
        return { section, sectionIndex, column, columnIndex, block: column.blocks[index]!, index };
    }
  return null;
}

export function findColumn(layout: Layout, id: string): ColumnLocation | null {
  for (const [sectionIndex, section] of layout.sections.entries()) {
    const columnIndex = section.columns.findIndex((c) => c.id === id);
    if (columnIndex >= 0)
      return { section, sectionIndex, column: section.columns[columnIndex]!, columnIndex };
  }
  return null;
}

export function findSection(layout: Layout, id: string): { section: Section; index: number } | null {
  const index = layout.sections.findIndex((s) => s.id === id);
  return index < 0 ? null : { section: layout.sections[index]!, index };
}

export const allBlocks = (layout: Layout): Block[] =>
  layout.sections.flatMap((s) => s.columns.flatMap((c) => c.blocks));

function withSection(layout: Layout, id: string, change: (s: Section) => Section): Layout {
  const found = findSection(layout, id);
  if (!found) return layout;
  const next = change(found.section);
  return next === found.section
    ? layout
    : { ...layout, sections: replaceAt(layout.sections, found.index, next) };
}

function withColumn(layout: Layout, id: string, change: (c: Column) => Column): Layout {
  const at = findColumn(layout, id);
  if (!at) return layout;
  return withSection(layout, at.section.id, (s) => ({
    ...s,
    columns: replaceAt(s.columns, at.columnIndex, change(at.column)),
  }));
}

function withBlock(layout: Layout, id: string, change: (b: Block) => Block): Layout {
  const at = findBlock(layout, id);
  if (!at) return layout;
  const next = change(at.block);
  if (next === at.block) return layout;
  return withColumn(layout, at.column.id, (c) => ({
    ...c,
    blocks: replaceAt(c.blocks, at.index, next),
  }));
}

// Inserting

export function insertSection(layout: Layout, section: Section, index: number): Layout {
  return { ...layout, sections: insertAt(layout.sections, index, section) };
}

export function insertBlock(layout: Layout, block: Block, target: BlockTarget): Layout {
  switch (target.kind) {
    case "slot":
      return withColumn(layout, target.columnId, (c) => ({
        ...c,
        blocks: insertAt(c.blocks, target.index, block),
      }));
    case "column":
      return withSection(layout, target.sectionId, (s) => {
        if (s.columns.length >= MAX_COLUMNS) return s;
        const columns = insertAt(s.columns, target.index, createColumn(GRID, [block]));
        const spans = fitSpans(columns.map(() => 1));
        return { ...s, columns: columns.map((c, i) => ({ ...c, span: spans[i]! })) };
      });
    case "section": {
      const section = createSection();
      section.columns[0]!.blocks = [block];
      return insertSection(layout, section, target.index);
    }
  }
}

// Moving

/** True when the move would leave the page as it is. */
export function isNoopMove(layout: Layout, id: string, target: BlockTarget): boolean {
  const at = findBlock(layout, id);
  if (!at) return true;
  const alone = at.column.blocks.length === 1;
  switch (target.kind) {
    case "slot":
      return at.column.id === target.columnId && (target.index === at.index || target.index === at.index + 1);
    case "column":
      return (
        alone &&
        at.section.id === target.sectionId &&
        (target.index === at.columnIndex || target.index === at.columnIndex + 1)
      );
    case "section":
      return (
        alone &&
        at.section.columns.length === 1 &&
        (target.index === at.sectionIndex || target.index === at.sectionIndex + 1)
      );
  }
}

/**
 * Moves a block. A column or section created for the block replaces the one it leaves empty, so
 * dragging a lone block does not litter the page with empty containers.
 */
export function moveBlock(layout: Layout, id: string, target: BlockTarget): Layout {
  const at = findBlock(layout, id);
  if (!at || isNoopMove(layout, id, target)) return layout;
  if (target.kind === "slot" && !findColumn(layout, target.columnId)) return layout;
  if (target.kind === "column") {
    const into = findSection(layout, target.sectionId);
    if (!into) return layout;
    const frees = into.section.id === at.section.id && at.column.blocks.length === 1;
    if (into.section.columns.length - (frees ? 1 : 0) >= MAX_COLUMNS) return layout;
  }

  let next = withColumn(layout, at.column.id, (c) => ({ ...c, blocks: removeAt(c.blocks, at.index) }));
  let to = target;
  if (to.kind === "slot" && to.columnId === at.column.id && to.index > at.index)
    to = { ...to, index: to.index - 1 };

  const emptied = at.column.blocks.length === 1;
  if (to.kind === "column" && emptied && at.section.columns.length > 1) {
    if (to.sectionId === at.section.id && to.index > at.columnIndex) to = { ...to, index: to.index - 1 };
    next = removeColumn(next, at.column.id);
  }
  if (to.kind === "section" && at.section.columns.every((c) => c.blocks.every((b) => b.id === id))) {
    if (to.index > at.sectionIndex) to = { ...to, index: to.index - 1 };
    // The whole section moves, so its style and name survive.
    const { section } = findSection(layout, at.section.id)!;
    return insertSection(removeSection(layout, section.id), section, to.index);
  }
  return insertBlock(next, at.block, to);
}

/** `index` refers to the order before the move. */
export function moveSection(layout: Layout, id: string, index: number): Layout {
  const found = findSection(layout, id);
  if (!found) return layout;
  const to = clamp(index > found.index ? index - 1 : index, 0, layout.sections.length - 1);
  if (to === found.index) return layout;
  return {
    ...layout,
    sections: insertAt(removeAt(layout.sections, found.index), to, found.section),
  };
}

export function moveColumn(layout: Layout, id: string, delta: -1 | 1): Layout {
  const at = findColumn(layout, id);
  if (!at) return layout;
  const to = at.columnIndex + delta;
  if (to < 0 || to >= at.section.columns.length) return layout;
  return withSection(layout, at.section.id, (s) => ({
    ...s,
    columns: insertAt(removeAt(s.columns, at.columnIndex), to, at.column),
  }));
}

/**
 * Next position for keyboard moves: within the column first, then the neighbouring column, then the
 * neighbouring section. Null at the ends of the page.
 */
export function stepTarget(layout: Layout, id: string, delta: -1 | 1): BlockTarget | null {
  const at = findBlock(layout, id);
  if (!at) return null;
  if (delta < 0 && at.index > 0) return { kind: "slot", columnId: at.column.id, index: at.index - 1 };
  if (delta > 0 && at.index < at.column.blocks.length - 1)
    return { kind: "slot", columnId: at.column.id, index: at.index + 2 };
  const columns = layout.sections.flatMap((s) => s.columns);
  const next = columns[columns.findIndex((c) => c.id === at.column.id) + delta];
  if (!next) return null;
  return { kind: "slot", columnId: next.id, index: delta > 0 ? 0 : next.blocks.length };
}

/** Same row in the column to the left or right, for keyboard moves across a section. */
export function sideTarget(layout: Layout, id: string, delta: -1 | 1): BlockTarget | null {
  const at = findBlock(layout, id);
  const next = at?.section.columns[at.columnIndex + delta];
  if (!at || !next) return null;
  return { kind: "slot", columnId: next.id, index: Math.min(at.index, next.blocks.length) };
}

// Removing

export function removeBlock(layout: Layout, id: string): Layout {
  const at = findBlock(layout, id);
  if (!at) return layout;
  return withColumn(layout, at.column.id, (c) => ({ ...c, blocks: removeAt(c.blocks, at.index) }));
}

export function removeSection(layout: Layout, id: string): Layout {
  const sections = layout.sections.filter((s) => s.id !== id);
  return sections.length === layout.sections.length ? layout : { ...layout, sections };
}

/** Removes a column; its blocks join the neighbour and the freed width is shared out. */
export function removeColumn(layout: Layout, id: string): Layout {
  const at = findColumn(layout, id);
  if (!at || at.section.columns.length === 1) return layout;
  return withSection(layout, at.section.id, (s) => {
    const neighbour = at.columnIndex === 0 ? 1 : at.columnIndex - 1;
    const columns = s.columns.map((c, i) =>
      i !== neighbour
        ? c
        : {
            ...c,
            span: c.span + at.column.span,
            blocks:
              at.columnIndex === 0 ? [...at.column.blocks, ...c.blocks] : [...c.blocks, ...at.column.blocks],
          },
    );
    return { ...s, columns: removeAt(columns, at.columnIndex) };
  });
}

// Duplicating

export const cloneBlock = (block: Block): Block => ({
  ...structuredClone(block),
  id: newId("blk"),
});

export const cloneSection = (section: Section): Section => ({
  ...structuredClone(section),
  id: newId("sec"),
  columns: section.columns.map((c) => ({
    ...c,
    id: newId("col"),
    blocks: c.blocks.map(cloneBlock),
  })),
});

export function duplicateBlock(layout: Layout, id: string): { layout: Layout; id: string } | null {
  const at = findBlock(layout, id);
  if (!at) return null;
  const copy = cloneBlock(at.block);
  const target: BlockTarget = { kind: "slot", columnId: at.column.id, index: at.index + 1 };
  return { layout: insertBlock(layout, copy, target), id: copy.id };
}

export function duplicateSection(layout: Layout, id: string): { layout: Layout; id: string } | null {
  const found = findSection(layout, id);
  if (!found) return null;
  const copy = cloneSection(found.section);
  if (copy.name) copy.name = `${copy.name} copy`;
  return { layout: insertSection(layout, copy, found.index + 1), id: copy.id };
}

// Columns

/** Applies a column preset. Blocks of dropped columns move to the last remaining one. */
export function setColumns(layout: Layout, sectionId: string, spans: number[]): Layout {
  if (spans.length < 1 || spans.length > MAX_COLUMNS) return layout;
  const widths =
    spans.reduce((a, b) => a + b, 0) > GRID || spans.some((s) => s < 1) ? fitSpans(spans) : spans;
  return withSection(layout, sectionId, (s) => {
    if (s.columns.length === widths.length && s.columns.every((c, i) => c.span === widths[i])) return s;
    const columns = widths.map((span, i) => {
      const old = s.columns[i];
      return old ? { ...old, span } : createColumn(span);
    });
    const orphans = s.columns.slice(widths.length).flatMap((c) => c.blocks);
    const last = columns[columns.length - 1]!;
    if (orphans.length) columns[columns.length - 1] = { ...last, blocks: [...last.blocks, ...orphans] };
    return { ...s, columns };
  });
}

/** Moves the divider after column `divider`; the pair keeps its combined width. */
export function resizeColumns(layout: Layout, sectionId: string, divider: number, leftSpan: number): Layout {
  return withSection(layout, sectionId, (s) => {
    const left = s.columns[divider];
    const right = s.columns[divider + 1];
    if (!left || !right) return s;
    const pair = left.span + right.span;
    const span = clamp(Math.round(leftSpan), 1, pair - 1);
    if (span === left.span) return s;
    return {
      ...s,
      columns: s.columns.map((c, i) =>
        i === divider ? { ...c, span } : i === divider + 1 ? { ...c, span: pair - span } : c,
      ),
    };
  });
}

// Properties

export function updateProps(layout: Layout, id: string, patch: object): Layout {
  return withBlock(layout, id, (b) => ({ ...b, props: { ...b.props, ...patch } }) as Block);
}

export function updateStyle(layout: Layout, id: string, patch: Partial<BoxStyle>): Layout {
  if (findSection(layout, id))
    return withSection(layout, id, (s) => ({ ...s, style: { ...s.style, ...patch } }));
  return withBlock(layout, id, (b) => ({ ...b, style: { ...b.style, ...patch } }));
}

export const renameSection = (layout: Layout, id: string, name: string): Layout =>
  withSection(layout, id, (s) => (s.name === name ? s : { ...s, name }));

export const updateTheme = (layout: Layout, patch: Partial<Theme>): Layout => ({
  ...layout,
  theme: { ...layout.theme, ...patch },
});

export const updateSettings = (layout: Layout, patch: Partial<PageSettings>): Layout => ({
  ...layout,
  settings: { ...layout.settings, ...patch },
});
