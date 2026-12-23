import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ops from "../model/ops";
import { createBlock } from "../model/schema";
import { layoutOf } from "../model/testing";
import type { Layout } from "../model/types";
import { Frame } from "./frame";
import { insertLink, toggleList, toggleWrap } from "./markdown";
import { morph } from "./morph";
import { RenderQueue } from "./render-queue";

const parse = (html: string) => new DOMParser().parseFromString(html, "text/html").body;

describe("morph", () => {
  it.each([
    ["<p>a</p>", "<p>b</p>"],
    ["<p class=x>a</p>text", "<div>a</div><!-- c --><p id=y>z</p>"],
    ["", "<ul><li>1</li><li>2</li></ul>"],
    ["<ul><li>1</li><li>2</li></ul>", ""],
    [
      '<i data-block="a">1</i><i data-block="b">2</i><i data-block="c">3</i>',
      '<i data-block="c">3</i>x<i data-block="d">4</i><i data-block="a">1!</i>',
    ],
    ['<i data-block="a">1</i>', '<b data-block="a">1</b>'],
  ])("turns %s into %s", (from, to) => {
    const body = parse(from);
    morph(body, parse(to));
    expect(body.innerHTML).toBe(parse(to).innerHTML);
  });

  it("keeps elements with the same identity", () => {
    const body = parse('<p data-block="a"><img src="/x.png"></p><p data-block="b">b</p>');
    const image = body.querySelector("img");
    morph(body, parse('<p data-block="b">B</p><p data-block="a"><img src="/x.png">!</p>'));
    expect(body.querySelector("img")).toBe(image);
  });
});

const render = (layout: Layout) =>
  `<!doctype html><html><head></head><body><main>${layout.sections
    .map(
      (s) =>
        `<section data-section="${s.id}"><div class="row">${s.columns
          .map(
            (c) =>
              `<div data-column="${c.id}">${c.blocks
                .map(
                  (b) => `<div data-block="${b.id}"><h2>${"text" in b.props ? b.props.text : ""}</h2></div>`,
                )
                .join("")}</div>`,
          )
          .join("")}</div></section>`,
    )
    .join("")}</main><footer>Powered</footer></body></html>`;

/** Structure of the document in the notation of `layoutOf`. */
const read = (doc: Document) =>
  [...doc.querySelectorAll("[data-section]")].map((s) =>
    [...s.querySelectorAll("[data-column]")].map((c) =>
      [...c.querySelectorAll("[data-block]")].map((b) => b.getAttribute("data-block")),
    ),
  );

it("reuses elements that move to another parent", () => {
  const body = parse(
    '<header data-section="h"><i data-block="a">a</i></header><main><div data-section="m"><i data-block="b"><img></i></div></main>',
  );
  const [a, img] = [body.querySelector('[data-block="a"]'), body.querySelector("img")];
  const next =
    '<header data-section="h"><p><i data-block="b"><img></i></p></header><main><div data-section="m"><i data-block="a">a</i></div></main>';
  morph(body, parse(next));
  expect(body.innerHTML).toBe(parse(next).innerHTML);
  expect(body.querySelector('[data-block="a"]')).toBe(a);
  expect(body.querySelector("img")).toBe(img);
});

describe("optimistic structure", () => {
  const base = layoutOf([["a", "b"], ["c"]], [["d"]]);
  let frame: Frame;
  let doc: Document;

  beforeEach(async () => {
    // jsdom does not load srcdoc, so the document is written by hand.
    const iframe = document.createElement("iframe");
    document.body.append(iframe);
    frame = new Frame(iframe);
    const shown = frame.show(render(base), base);
    iframe.dispatchEvent(new Event("load"));
    await shown;
    doc = frame.doc!;
    doc.documentElement.innerHTML = parse(render(base)).ownerDocument.documentElement.innerHTML;
  });
  afterEach(() => document.body.replaceChildren());

  it.each<[string, (l: Layout) => Layout]>([
    ["moves within a column", (l) => ops.moveBlock(l, "a", { kind: "slot", columnId: "s0c0", index: 2 })],
    ["moves across sections", (l) => ops.moveBlock(l, "a", { kind: "slot", columnId: "s1c0", index: 0 })],
    ["removes", (l) => ops.removeBlock(l, "b")],
    ["reorders sections", (l) => ops.moveSection(l, "s1", 0)],
    ["adds a column", (l) => ops.moveBlock(l, "b", { kind: "column", sectionId: "s1", index: 1 })],
    [
      "adds a section",
      (l) => ops.insertBlock(l, { ...createBlock("text"), id: "n" }, { kind: "section", index: 1 }),
    ],
    ["empties the page", (l) => ops.removeSection(ops.removeSection(l, "s0"), "s1")],
  ])("%s", (_, change) => {
    const next = change(base);
    frame.reconcile(next);
    expect(read(doc)).toEqual(next.sections.map((s) => s.columns.map((c) => c.blocks.map((b) => b.id))));
    expect(doc.querySelector("footer")?.previousElementSibling?.tagName).toBe("MAIN");
  });

  it("updates heading text at once", () => {
    frame.reconcile(ops.updateProps(base, "a", { text: "Changed" }));
    expect(doc.querySelector('[data-block="a"] h2')!.textContent).toBe("Changed");
  });
});

describe("render queue", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("renders at once, then at the interval, with the latest value", async () => {
    const render = vi.fn(async (n: number) => `${n}`);
    const shown: string[] = [];
    const queue = new RenderQueue<number>({ render, onHtml: (h) => shown.push(h), onError: () => {} });
    for (let n = 0; n < 10; n++) queue.request(n);
    await vi.advanceTimersByTimeAsync(0);
    expect(shown).toEqual(["0"]);
    await vi.advanceTimersByTimeAsync(150);
    expect(shown).toEqual(["0", "9"]);
  });

  it("drops responses that arrive after a newer request", async () => {
    const waiting: ((html: string) => void)[] = [];
    const shown: string[] = [];
    const errors = vi.fn();
    const queue = new RenderQueue<number>({
      render: () => new Promise((resolve) => waiting.push(resolve)),
      onHtml: (h) => shown.push(h),
      onError: errors,
    });
    queue.request(1);
    await vi.advanceTimersByTimeAsync(200);
    queue.request(2);
    waiting[1]!("new");
    waiting[0]!("old");
    await vi.advanceTimersByTimeAsync(0);
    expect(shown).toEqual(["new"]);
    queue.request(3);
    queue.stop();
    await vi.advanceTimersByTimeAsync(500);
    expect(waiting).toHaveLength(2);
    expect(errors).not.toHaveBeenCalled();
  });
});

describe("Markdown commands", () => {
  it("toggles emphasis", () => {
    const on = toggleWrap("say hello", 4, 9, "**");
    expect(on).toEqual({ value: "say **hello**", start: 6, end: 11 });
    expect(toggleWrap(on.value, on.start, on.end, "**")).toEqual({ value: "say hello", start: 4, end: 9 });
    expect(toggleWrap(on.value, on.start, on.end, "*").value).toBe("say ***hello***");
    expect(toggleWrap("", 0, 0, "*")).toEqual({ value: "**", start: 1, end: 1 });
  });

  it("creates links and selects what is missing", () => {
    const link = insertLink("see docs", 4, 8);
    expect(link.value).toBe("see [docs](https://)");
    expect(link.value.slice(link.start, link.end)).toBe("https://");
    const url = insertLink("https://a.b", 0, 11);
    expect(url.value).toBe("[link text](https://a.b)");
    expect(url.value.slice(url.start, url.end)).toBe("link text");
  });

  it("toggles lists over whole lines", () => {
    expect(toggleList("intro\none\ntwo", 7, 11).value).toBe("intro\n\n- one\n- two");
    expect(toggleList("- one\n- two", 0, 11).value).toBe("one\ntwo");
  });
});
