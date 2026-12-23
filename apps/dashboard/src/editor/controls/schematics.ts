import type { BlockType } from "../model/types";

/**
 * Small drawings of what a block looks like, on a 88 × 48 canvas. Classes: `t` text, `m` muted line,
 * `f` filled surface, `o` outline, `a` accent, `u` operational, `d` down, `w` degraded, `p` planned.
 */
const bar = (x: number, y: number, w: number, h: number, c: string, r = 1.5) =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" class="${c}"/>`;
const dot = (x: number, y: number, c: string, r = 2.5) =>
  `<circle cx="${x}" cy="${y}" r="${r}" class="${c}"/>`;
const ticks = (x: number, y: number, n: number, bad: number[] = [], h = 7) =>
  Array.from({ length: n }, (_, i) => bar(x + i * 4, y, 2.6, h, bad.includes(i) ? "w" : "u", 0.8)).join("");

export const SCHEMATICS: Record<BlockType, string> = {
  overall_status: bar(6, 14, 76, 20, "us", 3) + dot(17, 24, "u", 4) + bar(26, 22, 42, 4, "t"),
  monitor_list: `${bar(8, 7, 26, 3, "t")}${ticks(8, 13, 18, [11])}${bar(8, 28, 20, 3, "t")}${ticks(8, 34, 18)}`,
  service_groups:
    `${bar(6, 6, 76, 11, "o", 2.5)}${bar(12, 10, 24, 3, "t")}<path d="M72 10.5l3 3 3-3" class="l"/>` +
    `${bar(6, 21, 76, 21, "o", 2.5)}${bar(12, 25, 30, 3, "t")}<path d="M72 28l3-3 3 3" class="l"/>${bar(16, 32, 20, 2.5, "m")}${dot(75, 33, "u", 2)}${bar(16, 37, 26, 2.5, "m")}${dot(75, 38, "u", 2)}`,
  uptime_stats: [7, 33, 59]
    .map((x) => bar(x, 14, 22, 20, "o", 2.5) + bar(x + 4, 19, 14, 5, "t") + bar(x + 4, 28, 9, 2.5, "m"))
    .join(""),
  response_chart:
    '<path d="M8 40h72M8 28h72M8 16h72" class="g"/><path d="M8 34l10-4 9 3 10-13 9 8 11-9 11 5 12-10" class="c"/>',
  active_incidents:
    bar(6, 10, 76, 28, "ds", 3) +
    dot(15, 19, "d", 3) +
    bar(22, 17, 38, 4, "t") +
    bar(22, 25, 50, 2.5, "m") +
    bar(22, 30, 32, 2.5, "m"),
  incident_history:
    `<path d="M14 8v32" class="g"/>${dot(14, 11, "u")}${bar(22, 9, 22, 3, "t")}${bar(22, 14, 44, 2.5, "m")}` +
    `${dot(14, 25, "w")}${bar(22, 23, 28, 3, "t")}${bar(22, 28, 50, 2.5, "m")}${dot(14, 38, "u")}${bar(22, 36, 18, 3, "t")}`,
  maintenance:
    `${bar(8, 10, 20, 28, "o", 2.5)}${bar(8, 10, 20, 7, "p", 2.5)}${bar(13, 23, 10, 8, "t", 1)}` +
    `${bar(36, 13, 34, 4, "t")}${bar(36, 22, 44, 2.5, "m")}${bar(36, 28, 28, 2.5, "m")}`,
  provider_announcements:
    `<path d="M14 20a4 4 0 0 1 .4-8 5.5 5.5 0 0 1 10.6.4 3.8 3.8 0 0 1-.6 7.6z" class="l"/>${bar(34, 11, 40, 3.5, "t")}${bar(34, 17, 28, 2.5, "m")}` +
    `<path d="M8 25.500h72" class="g"/>${dot(19, 34, "w", 3)}${bar(34, 31, 34, 3.5, "t")}${bar(34, 37, 42, 2.5, "m")}`,
  heading: '<text x="44" y="31" text-anchor="middle" class="h">Heading</text>',
  text: [11, 17, 23, 29, 35].map((y, i) => bar(12, y, [64, 58, 62, 54, 30][i]!, 2.8, "m")).join(""),
  image: `${bar(16, 8, 56, 32, "f", 3)}${dot(30, 18, "m", 3.5)}<path d="M18 38l14-12 8 6 12-11 18 15" class="l"/>`,
  button: `${bar(22, 16, 44, 16, "a", 4)}${bar(32, 22.5, 24, 3, "on")}`,
  header: `${bar(6, 17, 14, 14, "a", 3)}${bar(25, 22, 18, 4, "t")}${bar(54, 22.5, 11, 3, "m")}${bar(70, 22.5, 11, 3, "m")}`,
  separator: `${bar(12, 11, 48, 2.8, "m")}<path d="M8 24h72" class="s"/>${bar(12, 34, 40, 2.8, "m")}`,
  footer: `<path d="M6 16h76" class="g"/>${bar(6, 25, 30, 3, "m")}${bar(54, 25, 12, 3, "t")}${bar(70, 25, 12, 3, "t")}`,
  contact:
    `<path d="M10 14h14v10H10zM10.500 14.500l6.500 5.500 6.500-5.500" class="l"/>${bar(31, 17, 42, 3.5, "t")}` +
    `<path d="M12 31c0 4 3 7 7 7l2-3-3-1.500-1.500 1c-.8-.6-1.500-1.500-2-2.500l1-1.500-1-3z" class="l"/>${bar(31, 32, 32, 3.5, "t")}`,
  social_links: [20, 36, 52, 68].map((x) => dot(x, 24, "o", 6) + dot(x, 24, "t", 2)).join(""),
  subscribe_form: `${bar(8, 10, 34, 4, "t")}${bar(8, 22, 48, 14, "o", 3)}${bar(13, 27.5, 24, 3, "m")}${bar(59, 22, 21, 14, "a", 3)}${bar(64, 27.5, 11, 3, "on")}`,
  plugin: '<path d="M38 12v7M50 12v7M33 19h22v6a11 11 0 0 1-22 0zM44 36v5" class="l"/>',
};
