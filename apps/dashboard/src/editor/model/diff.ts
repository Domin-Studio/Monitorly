import { blockLabel, sectionLabel } from "./catalog";
import type { Block, Layout, Section } from "./types";

export interface Change {
  kind: "added" | "removed" | "changed" | "moved";
  text: string;
}

const same = (a: unknown, b: unknown): boolean =>
  a === b || JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));

/** Key order differs between the server's JSON and ours. */
function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted);
  if (typeof value !== "object" || value === null) return value;
  return Object.fromEntries(
    Object.entries(value)
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([k, v]) => [k, sorted(v)]),
  );
}

export const sameLayout = (a: Layout, b: Layout): boolean => same(a, b);

/** Items that kept their relative order: a longest increasing subsequence of old positions. */
function stable(positions: number[]): Set<number> {
  const tails: number[] = [];
  const previous: number[] = [];
  positions.forEach((value, i) => {
    let at = 0;
    while (at < tails.length && positions[tails[at]!]! < value) at++;
    previous[i] = at > 0 ? tails[at - 1]! : -1;
    tails[at] = i;
  });
  const kept = new Set<number>();
  for (let i = tails[tails.length - 1] ?? -1; i >= 0; i = previous[i]!) kept.add(i);
  return kept;
}

interface Placed {
  block: Block;
  columnId: string;
}

const placed = (layout: Layout): Map<string, Placed> =>
  new Map(
    layout.sections.flatMap((s) =>
      s.columns.flatMap((c) => c.blocks.map((block) => [block.id, { block, columnId: c.id }] as const)),
    ),
  );

/** Moved ids among `next`, given the order in `prev`; both contain the same ids. */
function movedIds(prev: string[], next: string[]): Set<string> {
  const position = new Map(prev.map((id, i) => [id, i]));
  const kept = stable(next.map((id) => position.get(id)!));
  return new Set(next.filter((_, i) => !kept.has(i)));
}

/** Human-readable differences between two layouts, for the publish dialog and version history. */
export function summarise(from: Layout, to: Layout): Change[] {
  const changes: Change[] = [];
  const add = (kind: Change["kind"], text: string) => changes.push({ kind, text });

  const oldSections = new Map(from.sections.map((s, i) => [s.id, { s, i }]));
  const newSections = new Map(to.sections.map((s, i) => [s.id, { s, i }]));
  const name = (s: Section, i: number) => `section “${sectionLabel(s, i)}”`;

  const shared = (layout: Layout, other: Map<string, unknown>) =>
    layout.sections.map((s) => s.id).filter((id) => other.has(id));
  const movedSections = movedIds(shared(from, newSections), shared(to, oldSections));

  for (const [i, s] of to.sections.entries()) {
    const old = oldSections.get(s.id)?.s;
    if (!old) {
      add("added", `Added ${name(s, i)}`);
      continue;
    }
    if (movedSections.has(s.id)) add("moved", `Moved ${name(s, i)}`);
    if (old.name !== s.name) add("changed", `Renamed ${name(s, i)}`);
    if (!same(old.style, s.style)) add("changed", `Restyled ${name(s, i)}`);
    if (
      !same(
        old.columns.map((c) => [c.id, c.span]),
        s.columns.map((c) => [c.id, c.span]),
      )
    )
      add("changed", `Changed the columns of ${name(s, i)}`);
  }
  for (const [i, s] of from.sections.entries())
    if (!newSections.has(s.id)) add("removed", `Removed ${name(s, i)}`);

  const before = placed(from);
  const after = placed(to);
  const quote = (b: Block) => `“${blockLabel(b)}”`;
  const moved = new Set<string>();
  for (const column of to.sections.flatMap((s) => s.columns)) {
    const stayed = column.blocks.filter((b) => before.get(b.id)?.columnId === column.id);
    const ids = new Set(stayed.map((b) => b.id));
    const was = [...before.values()].filter((p) => ids.has(p.block.id)).map((p) => p.block.id);
    for (const id of movedIds(was, [...ids])) moved.add(id);
  }
  for (const [id, { block, columnId }] of after) {
    const old = before.get(id);
    if (!old) {
      // Blocks of a new section are covered by its own line.
      const home = to.sections.find((s) => s.columns.some((c) => c.id === columnId));
      if (home && oldSections.has(home.id)) add("added", `Added ${quote(block)}`);
      continue;
    }
    if (old.columnId !== columnId || moved.has(id)) add("moved", `Moved ${quote(block)}`);
    if (!same(old.block.props, block.props)) add("changed", `Edited ${quote(block)}`);
    if (!same(old.block.style, block.style)) add("changed", `Restyled ${quote(block)}`);
  }
  for (const [id, { block, columnId }] of before) {
    if (after.has(id)) continue;
    const home = from.sections.find((s) => s.columns.some((c) => c.id === columnId));
    if (home && newSections.has(home.id)) add("removed", `Removed ${quote(block)}`);
  }

  if (!same([from.theme.colors, from.theme.colors_dark], [to.theme.colors, to.theme.colors_dark]))
    add("changed", "Changed theme colours");
  const { colors: _a, colors_dark: _b, ...oldTheme } = from.theme;
  const { colors: _c, colors_dark: _d, ...newTheme } = to.theme;
  if (!same(oldTheme, newTheme)) add("changed", "Changed theme typography, shape or mode");
  const { custom_css: oldCss, ...oldSettings } = from.settings;
  const { custom_css: newCss, ...newSettings } = to.settings;
  if (!same(oldSettings, newSettings)) add("changed", "Changed page settings");
  if (oldCss !== newCss) add("changed", "Changed custom CSS");
  return changes;
}
