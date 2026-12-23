import {
  SCHEMA_VERSION,
  type Align,
  type Background,
  type Block,
  type BlockProps,
  type BlockType,
  type BoxStyle,
  type Column,
  type Device,
  type Layout,
  type Link,
  type MonitorRef,
  type PageSettings,
  type Palette,
  type Section,
  type ServiceGroup,
  type SocialLink,
  type Theme,
} from "./types.ts";

export const GRID = 12;
export const MAX_COLUMNS = 4;

const ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz";

/** Prefixed random identifier; 80 bits, so collisions within a page are not a concern. */
export function newId(prefix: "sec" | "col" | "blk"): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return `${prefix}_${Array.from(bytes, (b) => ALPHABET[b & 31]).join("")}`;
}

export const LIGHT: Palette = {
  background: "#f7f8f8",
  surface: "#ffffff",
  text: "#14191c",
  muted: "#5b666c",
  border: "#dfe4e6",
  accent: "#2f4de0",
  up: "#1a8754",
  degraded: "#b7791f",
  down: "#c8372d",
  maintenance: "#5f7085",
};

export const DARK: Palette = {
  background: "#0f1416",
  surface: "#171e21",
  text: "#e8eded",
  muted: "#93a1a6",
  border: "#29343a",
  accent: "#93a5ff",
  up: "#3fb87f",
  degraded: "#e0a63f",
  down: "#ee6a5f",
  maintenance: "#9fb0c4",
};

export const defaultTheme = (): Theme => ({
  mode: "auto",
  colors: { ...LIGHT },
  colors_dark: { ...DARK },
  font_body: "system",
  font_heading: "system",
  font_size: 16,
  radius: 8,
  width: 880,
  surface_style: "outlined",
  background: { kind: "none" },
});

export const defaultStyle = (over: Partial<BoxStyle> = {}): BoxStyle => ({
  background: { kind: "none" },
  color: "",
  align: "left",
  padding_y: 0,
  padding_x: 0,
  margin_bottom: 24,
  width: "content",
  frame: "none",
  hide_on: [],
  ...over,
});

export const defaultSettings = (): PageSettings => ({
  title: "",
  description: "",
  favicon: "",
  social_image: "",
  custom_css: "",
  language: "",
  timezone: "",
  hide_powered_by: false,
});

/** Schema defaults; an insert from the library starts from friendlier content, see `blocks.ts`. */
export const DEFAULT_PROPS: { [T in BlockType]: () => BlockProps[T] } = {
  header: () => ({
    logo: "",
    logo_dark: "",
    logo_height: 36,
    title: "",
    links: [],
    show_subscribe: false,
  }),
  overall_status: () => ({
    variant: "banner",
    text_up: "",
    text_degraded: "",
    text_down: "",
    text_maintenance: "",
    show_updated: true,
  }),
  monitor_list: () => ({
    title: "",
    monitors: [],
    show_bars: true,
    days: 90,
    show_uptime: true,
    show_latency: false,
    density: "comfortable",
  }),
  service_groups: () => ({ groups: [], show_bars: true, days: 90 }),
  uptime_stats: () => ({ title: "", monitors: [], periods: [1, 7, 30, 90] }),
  response_chart: () => ({ title: "", monitors: [], hours: 24, height: 180 }),
  active_incidents: () => ({ title: "", show_empty: false }),
  incident_history: () => ({ title: "", days: 14, show_empty_days: false }),
  maintenance: () => ({ title: "", show_empty: false, show_completed: false }),
  provider_announcements: () => ({ title: "", providers: [], limit: 5 }),
  text: () => ({ markdown: "" }),
  heading: () => ({ text: "", level: 2 }),
  image: () => ({ url: "", alt: "", link: "", width: 100 }),
  button: () => ({ label: "", url: "", variant: "solid" }),
  separator: () => ({ variant: "line", spacing: 24 }),
  contact: () => ({ title: "", email: "", phone: "", url: "", note: "" }),
  social_links: () => ({ links: [] }),
  subscribe_form: () => ({ title: "", description: "", button: "" }),
  footer: () => ({ text: "", links: [] }),
  plugin: () => ({ plugin_id: "", component: "", config: {} }),
};

export const BLOCK_TYPES = Object.keys(DEFAULT_PROPS) as BlockType[];

export function createBlock<T extends BlockType>(
  type: T,
  props: Partial<BlockProps[T]> = {},
  style: Partial<BoxStyle> = {},
): Block {
  return {
    id: newId("blk"),
    style: defaultStyle(style),
    type,
    props: { ...DEFAULT_PROPS[type](), ...props },
  } as unknown as Block;
}

export const createColumn = (span: number, blocks: Block[] = []): Column => ({
  id: newId("col"),
  span,
  blocks,
});

export const createSection = (
  spans: number[] = [GRID],
  over: Partial<Omit<Section, "id" | "columns">> = {},
): Section => ({
  id: newId("sec"),
  name: "",
  style: defaultStyle(),
  ...over,
  columns: spans.map((span) => createColumn(span)),
});

type Raw = Record<string, unknown>;

const isRaw = (v: unknown): v is Raw => typeof v === "object" && v !== null && !Array.isArray(v);
const raw = (v: unknown): Raw => (isRaw(v) ? v : {});
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

/** Values of the default's type win; anything else falls back to the default. */
function fill<T extends object>(defaults: T, value: unknown): T {
  const source = raw(value);
  const out: Raw = { ...(defaults as Raw) };
  for (const key of Object.keys(out)) {
    const have = source[key];
    if (have === undefined || have === null) continue;
    if (typeof have === typeof out[key] && Array.isArray(have) === Array.isArray(out[key])) out[key] = have;
  }
  return out as T;
}

function background(value: unknown): Background {
  const v = raw(value);
  switch (v.kind) {
    case "solid":
      return fill({ kind: "solid", color: "" } as Background, v);
    case "gradient":
      return fill({ kind: "gradient", from: "", to: "", angle: 180 } as Background, v);
    case "image":
      return fill({ kind: "image", url: "", fit: "cover", overlay: "" } as Background, v);
    default:
      return { kind: "none" };
  }
}

const DEVICES: Device[] = ["desktop", "tablet", "mobile"];

function boxStyle(value: unknown): BoxStyle {
  const style = fill(defaultStyle(), value);
  style.background = background(style.background);
  style.hide_on = DEVICES.filter((d) => style.hide_on.includes(d));
  if (!(["left", "center", "right"] as Align[]).includes(style.align)) style.align = "left";
  return style;
}

const link = (v: unknown): Link => fill({ label: "", url: "" }, v);
const social = (v: unknown): SocialLink => fill({ network: "website", url: "" } as SocialLink, v);
const monitorRef = (v: unknown): MonitorRef => fill({ id: "", label: "", description: "" }, v);
const serviceGroup = (v: unknown): ServiceGroup => {
  const group = fill({ name: "", monitors: [], collapsed: false } as ServiceGroup, v);
  return { ...group, monitors: list(group.monitors).map(monitorRef) };
};
const strings = (v: unknown[]): string[] => v.filter((s): s is string => typeof s === "string");

function block(value: unknown, ids: Ids): Block | null {
  const v = raw(value);
  if (typeof v.type !== "string" || !(v.type in DEFAULT_PROPS)) return null;
  const type = v.type as BlockType;
  const props = fill(DEFAULT_PROPS[type](), v.props) as unknown as Raw;
  if (type === "plugin") props.config = raw(v.props).config ?? {};
  if (type === "monitor_list") props.monitors = list(props.monitors).map(monitorRef);
  if (type === "uptime_stats" || type === "response_chart") props.monitors = strings(list(props.monitors));
  if (type === "uptime_stats") props.periods = list(props.periods).filter((p) => typeof p === "number");
  if (type === "provider_announcements") props.providers = strings(list(props.providers));
  if (type === "service_groups") props.groups = list(props.groups).map(serviceGroup);
  if (type === "header" || type === "footer") props.links = list(props.links).map(link);
  if (type === "social_links") props.links = list(props.links).map(social);
  return { id: ids.claim(v.id, "blk"), style: boxStyle(v.style), type, props } as unknown as Block;
}

/** Keeps the first use of each identifier and replaces missing or repeated ones. */
class Ids {
  #seen = new Set<string>();
  claim(id: unknown, prefix: "sec" | "col" | "blk"): string {
    const kept = typeof id === "string" && id !== "" && !this.#seen.has(id) ? id : newId(prefix);
    this.#seen.add(kept);
    return kept;
  }
}

/**
 * Splits the grid between `count` columns in proportion to `weights`, giving each at least 1.
 * Used whenever a section would otherwise exceed the grid.
 */
export function fitSpans(weights: number[]): number[] {
  const total = weights.reduce((a, b) => a + Math.max(1, b), 0);
  const spans = weights.map((w) => Math.max(1, Math.floor((Math.max(1, w) / total) * GRID)));
  let rest = GRID - spans.reduce((a, b) => a + b, 0);
  for (let i = 0; rest > 0; i = (i + 1) % spans.length, rest--) spans[i]!++;
  for (let i = 0; rest < 0; i = (i + 1) % spans.length) {
    if (spans[i]! > 1) {
      spans[i]!--;
      rest++;
    }
  }
  return spans;
}

function section(value: unknown, ids: Ids): Section {
  const v = raw(value);
  const id = ids.claim(v.id, "sec");
  let columns = list(v.columns).map((c): Column => {
    const col = raw(c);
    const span = typeof col.span === "number" ? Math.round(col.span) : GRID;
    return {
      id: ids.claim(col.id, "col"),
      span: Math.min(GRID, Math.max(1, span)),
      blocks: list(col.blocks)
        .map((b) => block(b, ids))
        .filter((b) => b !== null),
    };
  });
  if (columns.length === 0) columns = [createColumn(GRID)];
  if (columns.length > MAX_COLUMNS) {
    const extra = columns.slice(MAX_COLUMNS).flatMap((c) => c.blocks);
    columns = columns.slice(0, MAX_COLUMNS);
    const last = columns[MAX_COLUMNS - 1]!;
    columns[MAX_COLUMNS - 1] = { ...last, blocks: [...last.blocks, ...extra] };
  }
  if (columns.reduce((sum, c) => sum + c.span, 0) > GRID) {
    const spans = fitSpans(columns.map((c) => c.span));
    columns = columns.map((c, i) => ({ ...c, span: spans[i]! }));
  }
  return {
    id,
    name: typeof v.name === "string" ? v.name : "",
    style: boxStyle(v.style),
    columns,
  };
}

/** Turns stored or pasted JSON into a complete layout the editor can rely on. */
export function normaliseLayout(value: unknown): Layout {
  const v = raw(value);
  const ids = new Ids();
  const theme = fill(defaultTheme(), v.theme);
  theme.colors = fill({ ...LIGHT }, theme.colors);
  theme.colors_dark = fill({ ...DARK }, theme.colors_dark);
  theme.background = background(theme.background);
  return {
    version: typeof v.version === "number" ? v.version : SCHEMA_VERSION,
    theme,
    settings: fill(defaultSettings(), v.settings),
    sections: list(v.sections).map((s) => section(s, ids)),
  };
}

export const normaliseSection = (value: unknown): Section => section(value, new Ids());
export const normaliseBlock = (value: unknown): Block | null => block(value, new Ids());
