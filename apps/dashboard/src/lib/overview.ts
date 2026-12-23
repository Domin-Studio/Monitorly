export type Span = 4 | 6 | 8 | 12;
export interface WidgetSlot {
  /** Built-in name, or `plugin:<plugin id>:<widget>`. */
  id: string;
  span: Span;
}

export const BUILT_IN: Record<string, { title: string; span: Span }> = {
  summary: { title: "Current state", span: 12 },
  incidents: { title: "Open incidents", span: 6 },
  announcements: { title: "Provider announcements", span: 6 },
  monitors: { title: "Monitors", span: 8 },
  events: { title: "Recent events", span: 4 },
  response: { title: "Response time", span: 8 },
  agents: { title: "Agents", span: 4 },
};

export const DEFAULT_LAYOUT: readonly WidgetSlot[] = [
  { id: "summary", span: 12 },
  { id: "incidents", span: 8 },
  { id: "announcements", span: 4 },
  { id: "monitors", span: 8 },
  { id: "events", span: 4 },
  { id: "response", span: 8 },
  { id: "agents", span: 4 },
];

/** Reads a stored layout. Anything malformed falls back to the default instead of an empty page. */
export function parseLayout(value: unknown): WidgetSlot[] {
  const widgets = (value as { widgets?: unknown } | null)?.widgets;
  if (!Array.isArray(widgets)) return [...DEFAULT_LAYOUT];
  const seen = new Set<string>();
  return widgets.flatMap((w): WidgetSlot[] => {
    const known = typeof w?.id === "string" && (w.id in BUILT_IN || w.id.startsWith("plugin:"));
    if (!known || seen.has(w.id)) return [];
    seen.add(w.id);
    return [{ id: w.id, span: [4, 6, 8, 12].includes(w.span) ? w.span : 6 }];
  });
}

export const serializeLayout = (widgets: readonly WidgetSlot[]) => ({ version: 1, widgets });

export function move<T>(items: readonly T[], from: number, to: number): T[] {
  const copy = [...items];
  if (to < 0 || to >= copy.length) return copy;
  copy.splice(to, 0, ...copy.splice(from, 1));
  return copy;
}
