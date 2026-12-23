import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Autosave, SaveError, type SaveState } from "./autosave";
import { BLOCKS, LIBRARY, TEMPLATES, blockLabel, sectionLabel, starterBlock } from "./catalog";
import { contrast, contrastIssues, visiblePalettes } from "./color";
import { checkCss } from "./css";
import { sameLayout, summarise } from "./diff";
import { COALESCE_MS, LIMIT, commit, createHistory, redo, seal, undo } from "./history";
import { completeLink, linkProblem } from "./links";
import * as ops from "./ops";
import { PALETTES, matchPreset } from "./presets";
import {
  BLOCK_TYPES,
  LIGHT,
  createBlock,
  createSection,
  defaultTheme,
  normaliseBlock,
  normaliseSection,
} from "./schema";
import { forStorage } from "./storage";
import { layoutOf } from "./testing";

describe("history", () => {
  const put = (h: ReturnType<typeof createHistory<number>>, value: number, now: number, key?: string) =>
    commit(h, value, { label: `to ${value}`, selection: `s${value}`, now, key });

  it("undoes and redoes with the selection of each step", () => {
    let h = put(put(createHistory(0), 1, 0), 2, 0);
    h = undo(h);
    expect(h.present).toMatchObject({ value: 1, selection: "s1", label: "to 1" });
    h = undo(undo(h));
    expect(h.present.value).toBe(0);
    h = redo(redo(redo(h)));
    expect(h.present.value).toBe(2);
    expect(put(undo(h), 9, 0).future).toEqual([]);
  });

  it("returns to the element that was selected before the change", () => {
    const h = commit(createHistory(0), 1, { label: "x", selection: "copy", before: "original", now: 0 });
    expect(undo(h).present.selection).toBe("original");
    expect(redo(undo(h)).present.selection).toBe("copy");
  });

  it("coalesces quick changes with the same key only", () => {
    let h = put(createHistory(0), 1, 0, "a");
    h = put(h, 2, COALESCE_MS - 1, "a");
    h = put(h, 3, 2 * COALESCE_MS - 2, "a");
    expect(h.past).toHaveLength(1);
    h = put(h, 4, 3 * COALESCE_MS, "a");
    h = put(h, 5, 3 * COALESCE_MS, "b");
    h = put(seal(h), 6, 3 * COALESCE_MS, "b");
    h = put(h, 7, 3 * COALESCE_MS);
    h = put(h, 8, 3 * COALESCE_MS);
    expect(h.past.map((e) => e.value)).toEqual([0, 3, 4, 5, 6, 7]);
    expect(put(h, 8, 0)).toBe(h);
  });

  it("does not merge a new edit into an undone one", () => {
    let h = put(put(createHistory(0), 1, 0, "a"), 2, 10, "b");
    h = put(undo(h), 3, 20, "a");
    expect(h.past.map((e) => e.value)).toEqual([0, 1]);
  });

  it("keeps more than 100 steps and stays bounded", () => {
    let h = createHistory(0);
    for (let i = 1; i <= LIMIT + 50; i++) h = put(h, i, 0);
    expect(h.past).toHaveLength(LIMIT);
    for (let i = 0; i < LIMIT + 5; i++) h = undo(h);
    expect(h.present.value).toBe(50);
  });
});

describe("contrast", () => {
  it("matches the WCAG reference values", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
    expect(contrast("#ffffff80", "#000000")).toBeCloseTo(contrast("#808080", "#000000")!, 1);
    expect(contrast("red", "#ffffff")).toBeNull();
  });

  it("reports the worst ground once per colour", () => {
    const issues = contrastIssues({ ...LIGHT, muted: "#777777" });
    expect(issues).toHaveLength(1);
    expect(issues[0]).toMatchObject({ key: "muted", needed: 4.5 });
    expect(issues[0]!.message).toContain("page background has a contrast of 4.2:1");
  });

  it.each(
    PALETTES.flatMap((p) => [[`${p.name} light`, p.light] as const, [`${p.name} dark`, p.dark] as const]),
  )("%s passes AA", (_, palette) => expect(contrastIssues(palette)).toEqual([]));

  it("identifies presets and visible palettes", () => {
    for (const p of PALETTES) expect(matchPreset({ ...p.light }, { ...p.dark })?.id).toBe(p.id);
    expect(matchPreset({ ...LIGHT, text: "#000000" }, PALETTES[0]!.dark)).toBeNull();
    expect(visiblePalettes({ ...defaultTheme(), mode: "dark" })).toEqual(["colors_dark"]);
    expect(visiblePalettes(defaultTheme())).toHaveLength(2);
  });
});

describe("catalogue", () => {
  it("offers every block type and builds valid starters", () => {
    expect([...LIBRARY, "plugin"].sort()).toEqual([...BLOCK_TYPES].sort());
    for (const type of LIBRARY) {
      const block = starterBlock(type);
      expect(normaliseBlock(JSON.parse(JSON.stringify(block)))).toEqual(block);
      expect(blockLabel(block)).not.toBe("");
    }
  });

  it("builds independent, valid sections from templates", () => {
    for (const t of TEMPLATES) {
      const [a, b] = [t.build(), t.build()];
      expect(a.id).not.toBe(b.id);
      expect(a.columns.reduce((n, c) => n + c.span, 0)).toBe(12);
      expect(normaliseSection(JSON.parse(JSON.stringify(a)))).toEqual(a);
      expect(t.shape.map((c) => c.blocks)).toEqual(a.columns.map((c) => c.blocks.map((x) => x.type)));
    }
  });

  it("names blocks by their content", () => {
    expect(blockLabel(createBlock("text", { markdown: "## Hello **there** [friend](https://x.y)" }))).toBe(
      "Hello there friend",
    );
    expect(blockLabel(createBlock("heading"))).toBe("Heading");
    expect(blockLabel(createBlock("heading", { text: "x".repeat(80) }))).toHaveLength(36);
    expect(blockLabel(createBlock("button", { label: "Go" }))).toBe("Button: Go");
    const section = createSection();
    expect(sectionLabel(section, 2)).toBe("Section 3");
    section.columns[0]!.blocks = [createBlock("header"), createBlock("text")];
    expect(sectionLabel(section, 0)).toBe(`${BLOCKS.header.name} and 1 more`);
  });
});

describe("change summary", () => {
  const base = layoutOf([["a", "b", "c"]], [["d"]]);
  const texts = (next: typeof base) => summarise(base, next).map((c) => c.text);

  it("is empty for equal layouts whatever the key order", () => {
    const reordered = JSON.parse(JSON.stringify(base), (_, v) =>
      v && typeof v === "object" && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).reverse()) : v,
    );
    expect(texts(reordered)).toEqual([]);
    expect(sameLayout(base, reordered)).toBe(true);
  });

  it("names the one block that moved", () => {
    expect(texts(ops.moveBlock(base, "a", { kind: "slot", columnId: "s0c0", index: 3 }))).toEqual([
      "Moved “a”",
    ]);
    expect(texts(ops.moveBlock(base, "a", { kind: "slot", columnId: "s1c0", index: 0 }))).toEqual([
      "Moved “a”",
    ]);
  });

  it("describes additions, removals and edits", () => {
    expect(texts(ops.removeBlock(base, "b"))).toEqual(["Removed “b”"]);
    expect(texts(ops.updateProps(base, "b", { level: 3 }))).toEqual(["Edited “b”"]);
    expect(texts(ops.updateStyle(base, "b", { align: "center" }))).toEqual(["Restyled “b”"]);
    expect(texts(ops.removeSection(base, "s1"))).toEqual(["Removed section “Heading”"]);
    expect(texts(ops.moveSection(base, "s1", 0))).toHaveLength(1);
    expect(texts(ops.duplicateSection(base, "s1")!.layout)).toEqual(["Added section “Heading”"]);
    expect(texts(ops.updateSettings(base, { title: "x", custom_css: "a{}" }))).toEqual([
      "Changed page settings",
      "Changed custom CSS",
    ]);
    expect(texts(ops.updateTheme(base, { radius: 2, colors: { ...LIGHT, text: "#000000" } }))).toHaveLength(
      2,
    );
    expect(texts(ops.setColumns(base, "s1", [6, 6]))).toEqual(["Changed the columns of section “Heading”"]);
  });
});

describe("autosave", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  function setup(save: (v: { n: number }) => Promise<void>) {
    const states: SaveState[] = [];
    const spy = vi.fn(save);
    const autosave = new Autosave<{ n: number }>({ save: spy, onState: (s) => states.push(s) });
    return { autosave, states, save: spy };
  }

  it("debounces, but never waits longer than the limit", async () => {
    const { autosave, save } = setup(async () => {});
    for (let n = 0; n < 20; n++) {
      autosave.change({ n });
      await vi.advanceTimersByTimeAsync(400);
    }
    expect(save).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenLastCalledWith({ n: 19 });
    expect(autosave.clean).toBe(true);
  });

  it("runs one request at a time and saves edits made meanwhile", async () => {
    let finish = () => {};
    const { autosave, save, states } = setup(() => new Promise<void>((r) => (finish = r)));
    autosave.change({ n: 1 });
    await vi.advanceTimersByTimeAsync(1000);
    autosave.change({ n: 2 });
    await vi.advanceTimersByTimeAsync(5000);
    expect(save).toHaveBeenCalledTimes(1);
    finish();
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenCalledTimes(2);
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(states.at(-1)).toBe("saved");
  });

  it("retries while offline and keeps the newest value", async () => {
    let up = false;
    const { autosave, save, states } = setup(async () => {
      if (!up) throw new SaveError("offline", "No connection");
    });
    autosave.change({ n: 1 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(states.at(-1)).toBe("offline");
    autosave.change({ n: 2 });
    up = true;
    autosave.online();
    await vi.advanceTimersByTimeAsync(0);
    expect(save).toHaveBeenLastCalledWith({ n: 2 });
    expect(autosave.state).toBe("saved");
  });

  it("stops on a conflict until it is resolved", async () => {
    let conflict = true;
    const { autosave, save } = setup(async () => {
      if (conflict) throw new SaveError("conflict", "Saved elsewhere");
    });
    autosave.change({ n: 1 });
    await vi.advanceTimersByTimeAsync(1000);
    autosave.change({ n: 2 });
    await vi.advanceTimersByTimeAsync(60000);
    expect(save).toHaveBeenCalledTimes(1);
    expect(await autosave.flush()).toBe(false);
    conflict = false;
    expect(await autosave.resolve({ n: 2 })).toBe(true);
    expect(save).toHaveBeenLastCalledWith({ n: 2 });
    expect(autosave.clean).toBe(true);
  });

  it("reports a rejected draft and tries again after the next edit", async () => {
    let bad = true;
    const { autosave } = setup(async () => {
      if (bad) throw new SaveError("rejected", "Too many sections");
    });
    autosave.change({ n: 1 });
    expect(await autosave.flush()).toBe(false);
    expect(autosave.state).toBe("error");
    bad = false;
    autosave.change({ n: 2 });
    expect(await autosave.flush()).toBe(true);
  });
});

describe("links and custom CSS", () => {
  it("accepts what the renderer accepts", () => {
    for (const ok of ["", "https://a.example/x?y=1", "mailto:a@b.example", "tel:+4420", "/assets/x", "#top"])
      expect(linkProblem(ok), ok).toBeNull();
    for (const bad of ["example.com", "javascript:alert(1)", "//evil.example", "https://", "a b", "ftp://a"])
      expect(linkProblem(bad), bad).not.toBeNull();
  });

  it("completes bare domains and addresses", () => {
    expect(completeLink(" example.com/help ")).toBe("https://example.com/help");
    expect(completeLink("help@example.com")).toBe("mailto:help@example.com");
    expect(completeLink("https://x.y")).toBe("https://x.y");
    expect(completeLink("/status")).toBe("/status");
  });

  it("explains what the sanitiser removes", () => {
    const lines = (css: string) => checkCss(css).map((w) => w.line);
    expect(checkCss(".a { color: red }\n@media (min-width: 1px) { .b { content: '}' } }")).toEqual([]);
    expect(lines("/* @import\n*/\n@import 'x';")).toEqual([3]);
    expect(lines(".a{background:url(/assets/ast_1)}\n.b{background:url(https://x.y/z.png)}")).toEqual([2]);
    expect(lines(".a{position: fixed}")).toEqual([1]);
    expect(lines(".a{color:red")).toEqual([1]);
    expect(lines(".a{}}")).toEqual([1]);
  });
});

describe("saving unfinished entries", () => {
  const saved = (block: ReturnType<typeof createBlock>) => {
    const layout = layoutOf([[]]);
    layout.sections[0]!.columns[0]!.blocks = [block];
    return ops.allBlocks(forStorage(layout))[0]!.props;
  };

  it("leaves out what the server refuses and keeps the rest", () => {
    const links = [
      { label: "Half", url: "https:/" },
      { label: "", url: "" },
      { label: "Good", url: " https://a.example " },
    ];
    expect(saved(createBlock("footer", { links }))).toMatchObject({
      links: [{ label: "Good", url: "https://a.example" }],
    });
    expect(saved(createBlock("button", { label: "Go", url: "exam" }))).toMatchObject({
      label: "Go",
      url: "",
    });
    expect(saved(createBlock("contact", { email: "help@", phone: "ask", note: "x" }))).toMatchObject({
      email: "",
      phone: "",
      note: "x",
    });
    expect(saved(createBlock("image", { url: "https://x.y/z.png", link: "#top" }))).toMatchObject({
      url: "",
      link: "#top",
    });
  });

  it("saves a background image once it is chosen", () => {
    const layout = layoutOf([[]]);
    const image = { kind: "image", url: "", fit: "cover", overlay: "" } as const;
    const styled = ops.updateStyle(layout, "s0", { background: image });
    expect(forStorage(styled).sections[0]!.style.background).toEqual({ kind: "none" });
    const chosen = ops.updateStyle(layout, "s0", { background: { ...image, url: "/assets/ast_1" } });
    expect(forStorage(chosen)).toEqual(chosen);
  });
});
