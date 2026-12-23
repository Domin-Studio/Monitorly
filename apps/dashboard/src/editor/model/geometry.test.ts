import { describe, expect, it } from "vitest";
import * as g from "./geometry";
import { random } from "./testing";

const box = (left: number, top: number, w: number, h: number): g.Rect => ({
  left,
  top,
  right: left + w,
  bottom: top + h,
});
const page = box(0, 0, 1000, 700);
// Two columns of blocks, then a single full-width column, then an empty section.
const sections: g.SectionBox[] = [
  {
    id: "s0",
    rect: box(0, 0, 1000, 300),
    columns: [
      {
        id: "a",
        rect: box(0, 0, 490, 300),
        blocks: [
          { id: "a1", rect: box(0, 0, 490, 100) },
          { id: "a2", rect: box(0, 120, 490, 100) },
        ],
      },
      { id: "b", rect: box(510, 0, 490, 300), blocks: [{ id: "b1", rect: box(510, 0, 490, 100) }] },
    ],
  },
  {
    id: "s1",
    rect: box(0, 320, 1000, 200),
    columns: [
      { id: "c", rect: box(0, 320, 1000, 200), blocks: [{ id: "c1", rect: box(0, 320, 1000, 200) }] },
    ],
  },
  { id: "s2", rect: box(0, 540, 1000, 80), columns: [{ id: "d", rect: box(0, 540, 1000, 80), blocks: [] }] },
];
const target = (x: number, y: number) => g.blockDrop(sections, { x, y }, page).target;

describe("block drops", () => {
  it.each([
    ["before the first block", 200, 30, { kind: "slot", columnId: "a", index: 0 }],
    ["between blocks", 200, 110, { kind: "slot", columnId: "a", index: 1 }],
    ["below the last block", 200, 280, { kind: "slot", columnId: "a", index: 2 }],
    ["in the other column", 800, 80, { kind: "slot", columnId: "b", index: 1 }],
    ["into an empty column", 10, 580, { kind: "slot", columnId: "d", index: 0 }],
    ["left of everything", 5, 150, { kind: "column", sectionId: "s0", index: 0 }],
    ["between columns", 500, 50, { kind: "column", sectionId: "s0", index: 1 }],
    ["right of a single column", 990, 400, { kind: "column", sectionId: "s1", index: 1 }],
    ["above the page", 300, -40, { kind: "section", index: 0 }],
    ["in the seam between sections", 300, 310, { kind: "section", index: 1 }],
    ["below the page", 300, 690, { kind: "section", index: 3 }],
  ])("%s", (_, x, y, expected) => expect(target(x, y)).toEqual(expected));

  it("draws the line in the middle of the gap", () => {
    expect(g.blockDrop(sections, { x: 200, y: 110 }, page).line).toEqual({
      left: 0,
      right: 490,
      top: 110,
      bottom: 110,
    });
    expect(g.blockDrop(sections, { x: 500, y: 50 }, page).line).toMatchObject({ left: 500, right: 500 });
    expect(g.blockDrop(sections, { x: 200, y: 580 }, page).line).toEqual(sections[2]!.rect);
  });

  it("offers no side drop on stacked, narrow or full sections", () => {
    const stacked: g.SectionBox = {
      id: "m",
      rect: box(0, 0, 360, 400),
      columns: [
        { id: "x", rect: box(0, 0, 360, 200), blocks: [{ id: "x1", rect: box(0, 0, 360, 200) }] },
        { id: "y", rect: box(0, 200, 360, 200), blocks: [] },
      ],
    };
    expect(g.blockDrop([stacked], { x: 2, y: 150 }, page).target).toEqual({
      kind: "slot",
      columnId: "x",
      index: 1,
    });
    expect(g.blockDrop([stacked], { x: 2, y: 300 }, page).target).toEqual({
      kind: "slot",
      columnId: "y",
      index: 0,
    });
    const four: g.SectionBox = {
      id: "f",
      rect: page,
      columns: [0, 1, 2, 3].map((i) => ({
        id: `c${i}`,
        rect: box(i * 250, 0, 250, 700),
        blocks: [{ id: `b${i}`, rect: box(i * 250, 0, 250, 700) }],
      })),
    };
    expect(g.blockDrop([four], { x: 251, y: 100 }, page).target).toMatchObject({ kind: "slot" });
  });

  it("handles an empty page", () => {
    expect(g.blockDrop([], { x: 5, y: 5 }, page)).toMatchObject({ target: { kind: "section", index: 0 } });
    expect(g.sectionDrop([], { x: 5, y: 5 }, page).target).toEqual({ index: 0 });
  });

  it("always yields a target inside the document", () => {
    const r = random(3);
    for (let i = 0; i < 2000; i++) {
      const p = { x: r.int(1400) - 200, y: r.int(1000) - 150 };
      const { target: t, line } = g.blockDrop(sections, p, page);
      if (t.kind === "section") expect(t.index).toBeLessThanOrEqual(sections.length);
      if (t.kind === "slot") {
        const column = sections.flatMap((s) => s.columns).find((c) => c.id === t.columnId)!;
        expect(t.index).toBeLessThanOrEqual(column.blocks.length);
      }
      expect(line.right).toBeGreaterThanOrEqual(line.left);
      expect(line.bottom).toBeGreaterThanOrEqual(line.top);
    }
  });
});

describe("other geometry", () => {
  it("places sections by midpoint", () => {
    const at = (y: number) => g.sectionDrop(sections, { x: 1, y }, page).target.index;
    expect([at(10), at(200), at(500), at(650)]).toEqual([0, 1, 2, 3]);
  });

  it("finds blocks, then sections", () => {
    expect(g.hitTest(sections, { x: 20, y: 130 })).toEqual({ kind: "block", id: "a2" });
    expect(g.hitTest(sections, { x: 20, y: 250 })).toEqual({ kind: "section", id: "s0" });
    expect(g.hitTest(sections, { x: 20, y: 310 })).toBeNull();
  });

  it("snaps the divider to the grid", () => {
    const [left, right] = [box(0, 0, 600, 10), box(600, 0, 600, 10)];
    expect(g.spanAt(410, left, right, 12)).toBe(4);
    expect(g.spanAt(-50, left, right, 12)).toBe(1);
    expect(g.spanAt(5000, left, right, 12)).toBe(11);
    expect(g.spanAt(5, box(0, 0, 0, 0), box(0, 0, 0, 0), 6)).toBe(3);
  });

  it("scrolls faster towards the edge and fits devices", () => {
    expect(g.autoScroll(300, 0, 600)).toBe(0);
    expect(g.autoScroll(0, 0, 600)).toBe(-18);
    expect(g.autoScroll(590, 0, 600)).toBeGreaterThan(g.autoScroll(550, 0, 600));
    expect(g.fitZoom(2000, 1280)).toBe(1);
    expect(g.fitZoom(960, 1280)).toBe(0.75);
    expect(g.fitZoom(10, 1280)).toBe(0.25);
  });

  it("resolves drops in the layers tree", () => {
    const row = (kind: g.TreeRow["kind"], id: string, i: number, s: number, columnId: string, index = 0) => ({
      kind,
      id,
      rect: box(0, i * 20, 200, 20),
      sectionIndex: s,
      columnId,
      index,
    });
    const rows: g.TreeRow[] = [
      row("section", "s0", 0, 0, "a"),
      row("block", "a1", 1, 0, "a", 0),
      row("block", "a2", 2, 0, "a", 1),
      row("section", "s1", 3, 1, "c"),
      row("block", "c1", 4, 1, "c", 0),
    ];
    const drop = (y: number, kind: "section" | "block") => g.treeDrop(rows, y, kind)?.target;
    expect(drop(5, "block")).toEqual({ kind: "slot", columnId: "a", index: 0 });
    expect(drop(35, "block")).toEqual({ kind: "slot", columnId: "a", index: 1 });
    expect(drop(41, "block")).toEqual({ kind: "slot", columnId: "a", index: 1 });
    expect(drop(500, "block")).toEqual({ kind: "slot", columnId: "c", index: 1 });
    expect(drop(5, "section")).toEqual({ index: 0 });
    expect(drop(45, "section")).toEqual({ index: 1 });
    expect(drop(500, "section")).toEqual({ index: 2 });
    expect(g.treeDrop([], 0, "block")).toBeNull();
  });
});
