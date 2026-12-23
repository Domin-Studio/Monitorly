import { describe, expect, it } from "vitest";
import * as ops from "./ops";
import { createBlock, createSection, fitSpans, normaliseLayout } from "./schema";
import { layoutOf, random, randomBlock, shape } from "./testing";
import type { Layout } from "./types";

const slot = (columnId: string, index: number): ops.BlockTarget => ({ kind: "slot", columnId, index });
const spans = (l: Layout, s = 0) => l.sections[s]!.columns.map((c) => c.span);

describe("moving blocks", () => {
  const base = layoutOf([["a", "b", "c"], ["d"]], [["e"]]);

  it.each([
    ["down past one", "a", slot("s0c0", 2), [["b", "a", "c"], ["d"]]],
    ["down to the end", "a", slot("s0c0", 3), [["b", "c", "a"], ["d"]]],
    ["up to the start", "c", slot("s0c0", 0), [["c", "a", "b"], ["d"]]],
    [
      "to another column",
      "b",
      slot("s0c1", 0),
      [
        ["a", "c"],
        ["b", "d"],
      ],
    ],
    [
      "beyond the end",
      "b",
      slot("s0c1", 99),
      [
        ["a", "c"],
        ["d", "b"],
      ],
    ],
  ])("moves %s", (_, id, target, expected) => {
    expect(shape(ops.moveBlock(base, id, target))[0]).toEqual(expected);
  });

  it("moves between sections and leaves the source column in place", () => {
    expect(shape(ops.moveBlock(base, "d", slot("s1c0", 1)))).toEqual([[["a", "b", "c"], []], [["e", "d"]]]);
  });

  it("returns the same layout when nothing would change", () => {
    for (const [id, target] of [
      ["b", slot("s0c0", 1)],
      ["b", slot("s0c0", 2)],
      ["missing", slot("s0c0", 0)],
      ["b", slot("missing", 0)],
      ["d", { kind: "column", sectionId: "s0", index: 1 }],
      ["d", { kind: "column", sectionId: "missing", index: 1 }],
      ["e", { kind: "section", index: 1 }],
      ["e", { kind: "section", index: 2 }],
    ] as const)
      expect(ops.moveBlock(base, id, target)).toBe(base);
  });

  it("creates a column and shares the width equally", () => {
    const next = ops.moveBlock(base, "b", { kind: "column", sectionId: "s0", index: 1 });
    expect(shape(next)[0]).toEqual([["a", "c"], ["b"], ["d"]]);
    expect(spans(next)).toEqual([4, 4, 4]);
  });

  it("replaces the column a lone block leaves behind", () => {
    const next = ops.moveBlock(base, "d", { kind: "column", sectionId: "s0", index: 0 });
    expect(shape(next)[0]).toEqual([["d"], ["a", "b", "c"]]);
    expect(spans(next)).toEqual([6, 6]);
  });

  it("refuses a fifth column but reorders four", () => {
    const four = layoutOf([["a", "x"], ["b"], ["c"], ["d"]]);
    expect(ops.moveBlock(four, "x", { kind: "column", sectionId: "s0", index: 0 })).toBe(four);
    const moved = ops.moveBlock(four, "d", { kind: "column", sectionId: "s0", index: 0 });
    expect(shape(moved)[0]).toEqual([["d"], ["a", "x"], ["b"], ["c"]]);
  });

  it("creates a section, or moves the whole section when the block is alone in it", () => {
    const split = ops.moveBlock(base, "a", { kind: "section", index: 2 });
    expect(shape(split)).toEqual([[["b", "c"], ["d"]], [["e"]], [["a"]]]);
    const styled = ops.renameSection(base, "s1", "Kept");
    const moved = ops.moveBlock(styled, "e", { kind: "section", index: 0 });
    expect(shape(moved)).toEqual([[["e"]], [["a", "b", "c"], ["d"]]]);
    expect(moved.sections[0]).toMatchObject({ id: "s1", name: "Kept" });
  });
});

describe("keyboard steps", () => {
  const base = layoutOf([["a", "b"], ["c"]], [["d"]]);
  const step = (id: string, delta: -1 | 1) => {
    const target = ops.stepTarget(base, id, delta);
    return target && shape(ops.moveBlock(base, id, target));
  };

  it("walks through columns and sections and stops at the ends", () => {
    expect(step("a", 1)).toEqual([[["b", "a"], ["c"]], [["d"]]]);
    expect(step("b", 1)).toEqual([[["a"], ["b", "c"]], [["d"]]]);
    expect(step("c", 1)).toEqual([[["a", "b"], []], [["c", "d"]]]);
    expect(step("d", -1)).toEqual([
      [
        ["a", "b"],
        ["c", "d"],
      ],
      [[]],
    ]);
    expect(step("a", -1)).toBeNull();
    expect(step("d", 1)).toBeNull();
  });

  it("moves sideways to the same row", () => {
    expect(ops.sideTarget(base, "b", 1)).toEqual(slot("s0c1", 1));
    expect(ops.sideTarget(base, "b", -1)).toBeNull();
    expect(ops.sideTarget(base, "d", 1)).toBeNull();
  });
});

describe("sections and columns", () => {
  const base = layoutOf([["a"], ["b"], ["c"]], [["d"]], [["e"]]);

  it("reorders sections with indices from before the move", () => {
    const ids = (l: Layout) => l.sections.map((s) => s.id).join();
    expect(ids(ops.moveSection(base, "s0", 2))).toBe("s1,s0,s2");
    expect(ids(ops.moveSection(base, "s0", 3))).toBe("s1,s2,s0");
    expect(ids(ops.moveSection(base, "s2", 0))).toBe("s2,s0,s1");
    expect(ops.moveSection(base, "s1", 1)).toBe(base);
    expect(ops.moveSection(base, "s1", 2)).toBe(base);
  });

  it("keeps blocks when a preset has fewer columns", () => {
    const next = ops.setColumns(base, "s0", [4, 8]);
    expect(shape(next)[0]).toEqual([["a"], ["b", "c"]]);
    expect(spans(next)).toEqual([4, 8]);
    expect(shape(ops.setColumns(next, "s0", [3, 3, 3, 3]))[0]).toEqual([["a"], ["b", "c"], [], []]);
    expect(ops.setColumns(base, "s0", [4, 4, 4])).toBe(base);
    expect(ops.setColumns(base, "s0", [])).toBe(base);
    expect(spans(ops.setColumns(base, "s0", [9, 9]))).toEqual([6, 6]);
  });

  it("resizes a pair without touching the others", () => {
    expect(spans(ops.resizeColumns(base, "s0", 0, 6))).toEqual([6, 2, 4]);
    expect(spans(ops.resizeColumns(base, "s0", 1, 99))).toEqual([4, 7, 1]);
    expect(spans(ops.resizeColumns(base, "s0", 1, -3))).toEqual([4, 1, 7]);
    expect(ops.resizeColumns(base, "s0", 2, 4)).toBe(base);
  });

  it("removes a column without losing its blocks", () => {
    const first = ops.removeColumn(base, "s0c0");
    expect(shape(first)[0]).toEqual([["a", "b"], ["c"]]);
    expect(spans(first)).toEqual([8, 4]);
    expect(shape(ops.removeColumn(base, "s0c2"))[0]).toEqual([["a"], ["b", "c"]]);
    expect(ops.removeColumn(base, "s1c0")).toBe(base);
  });

  it("moves columns", () => {
    expect(shape(ops.moveColumn(base, "s0c0", 1))[0]).toEqual([["b"], ["a"], ["c"]]);
    expect(ops.moveColumn(base, "s0c0", -1)).toBe(base);
  });
});

describe("duplicating and editing", () => {
  const base = layoutOf([["a", "b"]]);

  it("gives copies new identifiers and independent content", () => {
    const block = ops.duplicateBlock(base, "a")!;
    expect(shape(block.layout)).toEqual([[["a", block.id, "b"]]]);
    const section = ops.duplicateSection(ops.renameSection(base, "s0", "Top"), "s0")!;
    expect(section.layout.sections[1]!.name).toBe("Top copy");
    const ids = ops.allBlocks(section.layout).map((b) => b.id);
    expect(new Set(ids).size).toBe(4);
    expect(ops.duplicateBlock(base, "missing")).toBeNull();
  });

  it("changes one block and shares the rest", () => {
    const next = ops.updateProps(base, "a", { text: "Hello" });
    expect(ops.findBlock(next, "a")!.block.props).toMatchObject({ text: "Hello", level: 2 });
    expect(ops.findBlock(next, "b")!.block).toBe(ops.findBlock(base, "b")!.block);
    expect(ops.updateStyle(next, "s0", { padding_y: 40 }).sections[0]!.style.padding_y).toBe(40);
    expect(
      ops.updateStyle(next, "b", { align: "right" }).sections[0]!.columns[0]!.blocks[1]!.style.align,
    ).toBe("right");
    expect(ops.updateProps(base, "missing", {})).toBe(base);
  });
});

describe("random edits", () => {
  /** Everything the renderer and the editor rely on. */
  function invariants(layout: Layout, blocks: Set<string>) {
    const ids = [
      ...layout.sections.map((s) => s.id),
      ...layout.sections.flatMap((s) => s.columns.map((c) => c.id)),
      ...ops.allBlocks(layout).map((b) => b.id),
    ];
    expect(new Set(ids).size, "unique ids").toBe(ids.length);
    expect(new Set(ops.allBlocks(layout).map((b) => b.id)), "no lost blocks").toEqual(blocks);
    for (const { columns } of layout.sections) {
      expect(columns.length).toBeGreaterThanOrEqual(1);
      expect(columns.length).toBeLessThanOrEqual(4);
      expect(columns.every((c) => Number.isInteger(c.span) && c.span >= 1)).toBe(true);
      expect(columns.reduce((sum, c) => sum + c.span, 0)).toBeLessThanOrEqual(12);
    }
    expect(normaliseLayout(JSON.parse(JSON.stringify(layout)))).toEqual(layout);
  }

  it.each(Array.from({ length: 40 }, (_, seed) => seed))("keeps every invariant (seed %i)", (seed) => {
    const r = random(seed);
    let layout = layoutOf([["a", "b"], ["c"]], [["d"]], [[]]);
    let blocks = new Set(ops.allBlocks(layout).map((b) => b.id));

    for (let step = 0; step < 120; step++) {
      const columns = layout.sections.flatMap((s) => s.columns);
      const section = layout.sections.length ? r.pick(layout.sections).id : "none";
      const column = columns.length ? r.pick(columns).id : "none";
      const block = blocks.size ? r.pick([...blocks]) : "none";
      const target: ops.BlockTarget = r.pick([
        slot(column, r.int(6)),
        { kind: "column", sectionId: section, index: r.int(5) },
        { kind: "section", index: r.int(6) },
      ]);
      const before = JSON.stringify(layout);
      const previous = layout;
      switch (r.int(12)) {
        case 0: {
          const added = randomBlock(r);
          layout = ops.insertBlock(layout, added, target);
          if (layout !== previous) blocks.add(added.id);
          break;
        }
        case 1:
          layout = ops.insertSection(layout, createSection([6, 6]), r.int(6));
          break;
        case 2:
          layout = ops.removeBlock(layout, block);
          blocks.delete(block);
          break;
        case 3:
          layout = ops.removeSection(layout, section);
          blocks = new Set([...blocks].filter((id) => ops.findBlock(layout, id)));
          break;
        case 4: {
          const copy = ops.duplicateBlock(layout, block);
          if (copy) {
            layout = copy.layout;
            blocks.add(copy.id);
          }
          break;
        }
        case 5:
          layout = ops.setColumns(
            layout,
            section,
            Array.from({ length: r.int(6) }, () => r.int(13)),
          );
          break;
        case 6:
          layout = ops.resizeColumns(layout, section, r.int(4), r.int(16) - 2);
          break;
        case 7:
          layout = ops.removeColumn(layout, column);
          break;
        case 8:
          layout = ops.moveSection(layout, section, r.int(8));
          break;
        case 9: {
          const to = ops.stepTarget(layout, block, r.pick([-1, 1]));
          if (to) layout = ops.moveBlock(layout, block, to);
          break;
        }
        default:
          layout = ops.moveBlock(layout, block, target);
      }
      expect(JSON.stringify(previous), "input is not mutated").toBe(before);
      invariants(layout, blocks);
    }
  });

  it("fits any weights to the grid", () => {
    const r = random(7);
    for (let i = 0; i < 500; i++) {
      const spans = fitSpans(Array.from({ length: 1 + r.int(4) }, () => r.int(40)));
      expect(spans.reduce((a, b) => a + b, 0)).toBe(12);
      expect(Math.min(...spans)).toBeGreaterThanOrEqual(1);
    }
  });
});

describe("normalising stored documents", () => {
  it("fills in what is missing and drops what it cannot show", () => {
    const layout = normaliseLayout({
      sections: [
        {
          id: "s",
          columns: [
            {
              id: "c",
              span: 40,
              blocks: [
                { id: "x", type: "monitor_list", props: { monitors: [{ id: "mon_1" }], days: "no" } },
                {
                  id: "x",
                  type: "text",
                  props: { markdown: "hi" },
                  style: { align: "sideways", hide_on: ["tv"] },
                },
                { id: "y", type: "unknown" },
                null,
              ],
            },
          ],
        },
        "junk",
      ],
    });
    const blocks = ops.allBlocks(layout);
    expect(blocks.map((b) => b.type)).toEqual(["monitor_list", "text"]);
    expect(blocks[0]!.props).toMatchObject({
      days: 90,
      show_bars: true,
      monitors: [{ id: "mon_1", label: "", description: "" }],
    });
    expect(blocks[1]!.id).not.toBe("x");
    expect(blocks[1]!.style).toMatchObject({ align: "left", hide_on: [] });
    expect(layout.sections[0]!.columns[0]!.span).toBe(12);
    expect(layout.sections[1]!.columns).toHaveLength(1);
    expect(layout.theme.width).toBe(880);
  });

  it.each([null, undefined, 3, "x", []])("accepts %j as an empty page", (value) => {
    expect(normaliseLayout(value).sections).toEqual([]);
  });

  it("merges surplus columns", () => {
    const columns = Array.from({ length: 6 }, (_, i) => ({
      span: 2,
      blocks: [createBlock("heading", { text: `${i}` })],
    }));
    const [section] = normaliseLayout({ sections: [{ columns }] }).sections;
    expect(section!.columns.map((c) => c.blocks.length)).toEqual([1, 1, 1, 3]);
  });
});
