import type { IconName } from "../../ui/icons";
import { createBlock, createSection } from "./schema";
import type { Block, BlockProps, BlockType, BoxStyle, Section, SocialNetwork } from "./types";

export type GroupId = "status" | "content" | "layout" | "contact" | "plugins";

export const GROUPS: { id: GroupId; name: string }[] = [
  { id: "status", name: "Status" },
  { id: "content", name: "Content" },
  { id: "layout", name: "Layout" },
  { id: "contact", name: "Contact" },
];

export interface BlockInfo {
  name: string;
  description: string;
  group: GroupId;
  icon: IconName;
  /** Extra words that find the block in search. */
  keywords: string;
}

export const BLOCKS: Record<BlockType, BlockInfo> = {
  overall_status: {
    name: "Overall status",
    description: "One line that says whether everything works",
    group: "status",
    icon: "success",
    keywords: "banner operational summary",
  },
  monitor_list: {
    name: "Monitor list",
    description: "Monitors with status, uptime bars and latency",
    group: "status",
    icon: "monitor",
    keywords: "services components uptime bars history",
  },
  service_groups: {
    name: "Service groups",
    description: "Collapsible groups that show their worst status",
    group: "status",
    icon: "layers",
    keywords: "components collapse accordion",
  },
  uptime_stats: {
    name: "Uptime figures",
    description: "Uptime percentages for several periods",
    group: "status",
    icon: "clock",
    keywords: "sla percent availability statistics",
  },
  response_chart: {
    name: "Response time chart",
    description: "Latency of chosen monitors over time",
    group: "status",
    icon: "chart",
    keywords: "latency graph performance",
  },
  active_incidents: {
    name: "Active incidents",
    description: "Unresolved incidents and their updates",
    group: "status",
    icon: "incident",
    keywords: "outage problem issue",
  },
  incident_history: {
    name: "Incident history",
    description: "Past incidents grouped by day",
    group: "status",
    icon: "history",
    keywords: "past timeline log",
  },
  maintenance: {
    name: "Maintenance",
    description: "Planned and current maintenance windows",
    group: "status",
    icon: "wrench",
    keywords: "scheduled planned window",
  },
  provider_announcements: {
    name: "Provider announcements",
    description: "Notices from hosting and cloud providers",
    group: "status",
    icon: "cloud",
    keywords: "aws hetzner ovh upstream third party",
  },
  heading: {
    name: "Heading",
    description: "A title for part of the page",
    group: "content",
    icon: "tag",
    keywords: "title h1 h2",
  },
  text: {
    name: "Text",
    description: "Paragraphs, lists and links in Markdown",
    group: "content",
    icon: "text",
    keywords: "paragraph markdown copy rich",
  },
  image: {
    name: "Image",
    description: "A picture, optionally linked",
    group: "content",
    icon: "image",
    keywords: "picture photo logo",
  },
  button: {
    name: "Button",
    description: "A link that stands out",
    group: "content",
    icon: "link",
    keywords: "cta link action",
  },
  header: {
    name: "Header",
    description: "Logo, title and navigation links",
    group: "layout",
    icon: "page",
    keywords: "navigation logo top menu",
  },
  separator: {
    name: "Separator",
    description: "A line or empty space",
    group: "layout",
    icon: "minus",
    keywords: "divider line spacer gap",
  },
  footer: {
    name: "Footer",
    description: "Closing text and links",
    group: "layout",
    icon: "align",
    keywords: "bottom legal imprint",
  },
  contact: {
    name: "Contact details",
    description: "Email, phone and support link",
    group: "contact",
    icon: "user",
    keywords: "support email phone help",
  },
  social_links: {
    name: "Social links",
    description: "Links to your profiles",
    group: "contact",
    icon: "globe",
    keywords: "github mastodon twitter linkedin discord",
  },
  subscribe_form: {
    name: "Subscribe form",
    description: "Visitors sign up for email updates",
    group: "contact",
    icon: "mail",
    keywords: "newsletter notification email",
  },
  plugin: {
    name: "Plugin block",
    description: "Content supplied by an installed plugin",
    group: "plugins",
    icon: "plugin",
    keywords: "extension",
  },
};

/** Blocks offered in the library, in display order. Plugin blocks are listed separately. */
export const LIBRARY = (Object.keys(BLOCKS) as BlockType[]).filter((t) => t !== "plugin");

const STARTERS: { [T in BlockType]?: () => [Partial<BlockProps[T]>, Partial<BoxStyle>?] } = {
  heading: () => [{ text: "New heading" }, { margin_bottom: 12 }],
  text: () => [{ markdown: "Write something your visitors should know." }],
  button: () => [{ label: "Contact support", url: "" }],
  monitor_list: () => [{ title: "Services" }],
  service_groups: () => [{ groups: [{ name: "New group", monitors: [], collapsed: false }] }],
  uptime_stats: () => [{ title: "Uptime" }],
  response_chart: () => [{ title: "Response time" }],
  active_incidents: () => [{ title: "Active incidents", show_empty: true }],
  incident_history: () => [{ title: "Past incidents" }],
  maintenance: () => [{ title: "Scheduled maintenance", show_empty: true }],
  provider_announcements: () => [{ title: "Provider announcements" }],
  contact: () => [{ title: "Contact" }],
  social_links: () => [{ links: [{ network: "website", url: "" }] }],
  subscribe_form: () => [
    {
      title: "Get updates",
      description: "We send an email when something changes.",
      button: "Subscribe",
    },
  ],
  separator: () => [{}, { margin_bottom: 0 }],
};

/** A block as inserted from the library: complete enough to see and edit straight away. */
export function starterBlock<T extends BlockType>(type: T): Block {
  const [props, style] = STARTERS[type]?.() ?? [{}];
  return createBlock(type, props as Partial<BlockProps[T]>, style);
}

const plain = (markdown: string) =>
  markdown
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[#*_`>~]/g, "")
    .replace(/\s+/g, " ")
    .trim();

const shorten = (text: string, max = 36) =>
  text.length > max ? `${text.slice(0, max - 1).trimEnd()}…` : text;

/** Name shown in the layers list, the canvas label and announcements. */
export function blockLabel(block: Block): string {
  const base = BLOCKS[block.type].name;
  switch (block.type) {
    case "heading":
      return shorten(block.props.text.trim()) || base;
    case "text":
      return shorten(plain(block.props.markdown)) || base;
    case "button":
      return block.props.label.trim() ? `${base}: ${shorten(block.props.label)}` : base;
    case "image":
      return block.props.alt.trim() ? `${base}: ${shorten(block.props.alt)}` : base;
    case "plugin":
      return block.props.component || base;
    default: {
      const title = "title" in block.props ? block.props.title.trim() : "";
      return shorten(title) || base;
    }
  }
}

export function sectionLabel(section: Section, index: number): string {
  if (section.name.trim()) return section.name;
  const blocks = section.columns.flatMap((c) => c.blocks);
  const first = blocks[0];
  if (!first) return `Section ${index + 1}`;
  return BLOCKS[first.type].name + (blocks.length > 1 ? ` and ${blocks.length - 1} more` : "");
}

export const NETWORKS: { id: SocialNetwork; name: string; placeholder: string }[] = [
  { id: "website", name: "Website", placeholder: "https://example.com" },
  { id: "github", name: "GitHub", placeholder: "https://github.com/example" },
  { id: "mastodon", name: "Mastodon", placeholder: "https://mastodon.social/@example" },
  { id: "bluesky", name: "Bluesky", placeholder: "https://bsky.app/profile/example.com" },
  { id: "x", name: "X", placeholder: "https://x.com/example" },
  { id: "linkedin", name: "LinkedIn", placeholder: "https://linkedin.com/company/example" },
  { id: "discord", name: "Discord", placeholder: "https://discord.gg/example" },
  { id: "telegram", name: "Telegram", placeholder: "https://t.me/example" },
  { id: "youtube", name: "YouTube", placeholder: "https://youtube.com/@example" },
];

export const COLUMN_PRESETS: { spans: number[]; name: string }[] = [
  { spans: [12], name: "One column" },
  { spans: [6, 6], name: "Two equal columns" },
  { spans: [4, 8], name: "Narrow left, wide right" },
  { spans: [8, 4], name: "Wide left, narrow right" },
  { spans: [4, 4, 4], name: "Three equal columns" },
  { spans: [3, 6, 3], name: "Wide middle column" },
  { spans: [3, 3, 3, 3], name: "Four equal columns" },
];

export interface SectionTemplate {
  id: string;
  name: string;
  description: string;
  /** Shape drawn in the library: block types per column. */
  shape: { span: number; blocks: BlockType[] }[];
  build: () => Section;
}

function template(
  id: string,
  name: string,
  description: string,
  columns: { span: number; blocks: () => Block[] }[],
  over: Partial<Omit<Section, "id" | "columns">> = {},
): SectionTemplate {
  const build = () => {
    const section = createSection(
      columns.map((c) => c.span),
      { name, ...over, ...(over.style ? { style: structuredClone(over.style) } : {}) },
    );
    section.columns.forEach((c, i) => (c.blocks = columns[i]!.blocks()));
    return section;
  };
  return {
    id,
    name,
    description,
    shape: columns.map((c) => ({ span: c.span, blocks: c.blocks().map((b) => b.type) })),
    build,
  };
}

export const TEMPLATES: SectionTemplate[] = [
  template("top", "Page top", "Header and overall status", [
    { span: 12, blocks: () => [starterBlock("header"), starterBlock("overall_status")] },
  ]),
  template("live", "What is happening now", "Incidents beside maintenance", [
    { span: 6, blocks: () => [starterBlock("active_incidents")] },
    { span: 6, blocks: () => [starterBlock("maintenance")] },
  ]),
  template("services", "Services and uptime", "Monitors with uptime figures beside them", [
    { span: 8, blocks: () => [starterBlock("monitor_list")] },
    {
      span: 4,
      blocks: () => [
        createBlock(
          "uptime_stats",
          { title: "Uptime", periods: [7, 30, 90] },
          { frame: "surface", padding_x: 20, padding_y: 20 },
        ),
      ],
    },
  ]),
  template("performance", "Performance", "A heading, short text and a chart", [
    {
      span: 12,
      blocks: () => [
        createBlock("heading", { text: "Performance", level: 2 }, { margin_bottom: 8 }),
        createBlock(
          "text",
          { markdown: "Response times as measured from our monitoring locations." },
          { margin_bottom: 16 },
        ),
        createBlock("response_chart", { hours: 168, height: 220 }),
      ],
    },
  ]),
  template("history", "Past incidents", "Two weeks of incident history", [
    { span: 12, blocks: () => [starterBlock("incident_history")] },
  ]),
  template("support", "Help and updates", "Contact details beside a subscribe form", [
    {
      span: 6,
      blocks: () => [
        createBlock(
          "contact",
          { title: "Contact support", note: "We answer within one working day." },
          { frame: "surface", padding_x: 20, padding_y: 20 },
        ),
      ],
    },
    {
      span: 6,
      blocks: () => [
        createBlock(
          "subscribe_form",
          {
            title: "Get updates",
            description: "We send an email when something changes.",
            button: "Subscribe",
          },
          { frame: "surface", padding_x: 20, padding_y: 20 },
        ),
      ],
    },
  ]),
  template("notice", "Notice", "Centred message with a button", [
    {
      span: 12,
      blocks: () => [
        createBlock(
          "heading",
          { text: "We are moving to a new data centre", level: 2 },
          { align: "center", margin_bottom: 8 },
        ),
        createBlock(
          "text",
          { markdown: "Explain what changes, when, and what visitors need to do." },
          { align: "center", margin_bottom: 16 },
        ),
        createBlock(
          "button",
          { label: "Read the announcement", url: "" },
          { align: "center", margin_bottom: 0 },
        ),
      ],
    },
  ]),
  template("close", "Page bottom", "Social links and footer", [
    {
      span: 12,
      blocks: () => [
        starterBlock("separator"),
        createBlock(
          "social_links",
          { links: [{ network: "website", url: "" }] },
          { align: "center", margin_bottom: 8 },
        ),
        createBlock("footer", {}, { align: "center", margin_bottom: 0 }),
      ],
    },
  ]),
];
