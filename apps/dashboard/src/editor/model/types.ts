/** TypeScript mirror of `crates/status-pages/src/schema.rs`. */

export const SCHEMA_VERSION = 1;

export interface Layout {
  version: number;
  theme: Theme;
  settings: PageSettings;
  sections: Section[];
}

export interface PageSettings {
  title: string;
  description: string;
  favicon: string;
  social_image: string;
  custom_css: string;
  language: string;
  timezone: string;
  hide_powered_by: boolean;
}

export type Mode = "light" | "dark" | "auto";
export type FontStack = "system" | "serif" | "mono" | "rounded" | "humanist" | "geometric";
export type SurfaceStyle = "flat" | "outlined" | "raised";

export interface Theme {
  mode: Mode;
  colors: Palette;
  colors_dark: Palette;
  font_body: FontStack;
  font_heading: FontStack;
  font_size: number;
  radius: number;
  width: number;
  surface_style: SurfaceStyle;
  background: Background;
}

export interface Palette {
  background: string;
  surface: string;
  text: string;
  muted: string;
  border: string;
  accent: string;
  up: string;
  degraded: string;
  down: string;
  maintenance: string;
}

export type Background =
  | { kind: "none" }
  | { kind: "solid"; color: string }
  | { kind: "gradient"; from: string; to: string; angle: number }
  | { kind: "image"; url: string; fit: "cover" | "contain" | "tile"; overlay: string };

export type Device = "desktop" | "tablet" | "mobile";
export type Align = "left" | "center" | "right";

export interface BoxStyle {
  background: Background;
  color: string;
  align: Align;
  padding_y: number;
  padding_x: number;
  margin_bottom: number;
  width: "content" | "wide" | "full";
  frame: "none" | "surface" | "outline";
  hide_on: Device[];
}

export interface Section {
  id: string;
  name: string;
  style: BoxStyle;
  columns: Column[];
}

export interface Column {
  id: string;
  span: number;
  blocks: Block[];
}

export interface Link {
  label: string;
  url: string;
}

export type SocialNetwork =
  "github" | "x" | "mastodon" | "bluesky" | "linkedin" | "discord" | "telegram" | "youtube" | "website";

export interface SocialLink {
  network: SocialNetwork;
  url: string;
}

export interface MonitorRef {
  id: string;
  label: string;
  description: string;
}

export interface ServiceGroup {
  name: string;
  monitors: MonitorRef[];
  collapsed: boolean;
}

export interface BlockProps {
  header: {
    logo: string;
    logo_dark: string;
    logo_height: number;
    title: string;
    links: Link[];
    show_subscribe: boolean;
  };
  overall_status: {
    variant: "banner" | "card" | "text";
    text_up: string;
    text_degraded: string;
    text_down: string;
    text_maintenance: string;
    show_updated: boolean;
  };
  monitor_list: {
    title: string;
    monitors: MonitorRef[];
    show_bars: boolean;
    days: number;
    show_uptime: boolean;
    show_latency: boolean;
    density: "comfortable" | "compact";
  };
  service_groups: { groups: ServiceGroup[]; show_bars: boolean; days: number };
  uptime_stats: { title: string; monitors: string[]; periods: number[] };
  response_chart: { title: string; monitors: string[]; hours: number; height: number };
  active_incidents: { title: string; show_empty: boolean };
  incident_history: { title: string; days: number; show_empty_days: boolean };
  maintenance: { title: string; show_empty: boolean; show_completed: boolean };
  provider_announcements: { title: string; providers: string[]; limit: number };
  text: { markdown: string };
  heading: { text: string; level: number };
  image: { url: string; alt: string; link: string; width: number };
  button: { label: string; url: string; variant: "solid" | "outline" | "link" };
  separator: { variant: "line" | "dashed" | "space"; spacing: number };
  contact: { title: string; email: string; phone: string; url: string; note: string };
  social_links: { links: SocialLink[] };
  subscribe_form: { title: string; description: string; button: string };
  footer: { text: string; links: Link[] };
  plugin: { plugin_id: string; component: string; config: unknown };
}

export type BlockType = keyof BlockProps;

export type Block = {
  [T in BlockType]: { id: string; style: BoxStyle; type: T; props: BlockProps[T] };
}[BlockType];

export type BlockOf<T extends BlockType> = Extract<Block, { type: T }>;
