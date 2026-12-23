import { BLOCK_TYPES, createBlock, createSection, defaultSettings, defaultTheme } from "./schema";
import type { Layout, Section } from "./types";

/** Deterministic generator (mulberry32), so a failing property test can be replayed from its seed. */
export function random(seed: number) {
  let a = seed;
  const next = () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (max: number) => Math.floor(next() * max);
  return { next, int, pick: <T>(items: readonly T[]): T => items[int(items.length)]! };
}

/** Builds a layout from block names: sections → columns → block ids. */
export function layoutOf(...sections: string[][][]): Layout {
  return {
    version: 1,
    theme: defaultTheme(),
    settings: defaultSettings(),
    sections: sections.map((columns, s): Section => {
      const section = createSection(columns.map(() => Math.floor(12 / columns.length)));
      section.id = `s${s}`;
      section.columns.forEach((column, c) => {
        column.id = `s${s}c${c}`;
        column.blocks = columns[c]!.map((id) => ({ ...createBlock("heading", { text: id }), id }));
      });
      return section;
    }),
  };
}

/** The inverse of `layoutOf`, for compact assertions. */
export const shape = (layout: Layout): string[][][] =>
  layout.sections.map((s) => s.columns.map((c) => c.blocks.map((b) => b.id)));

export const randomBlock = (r: ReturnType<typeof random>) => createBlock(r.pick(BLOCK_TYPES));
