// Shared geometry and colour for every Monitorly brand asset.
//
// The system has one rule: bars are vertical, twice as wide as the gap between them, and every
// angle is 45 degrees. The mark, the illustrations and the diagrams are all built from it.

// Values mirror apps/dashboard/src/styles/tokens.css. `line` draws idle bars, `slot` empty ones.
const TOKENS = {
  ink: ['--text', '#131722', '#e9ecf3'],
  ink2: ['--text-2', '#4a5265', '#b0b8c9'],
  slot: ['--text-3', '#687084', '#8a93a8'],
  line: ['--border-strong', '#b9c0ce', '#414b63'],
  hair: ['--border', '#dde1e9', '#283042'],
  bg: ['--bg', '#f6f7f9', '#0e1118'],
  surface: ['--surface', '#ffffff', '#161a24'],
  surface2: ['--surface-2', '#eff1f5', '#1d2230'],
  accent: ['--accent', '#2f4de0', '#5b75ff'],
  accentText: ['--accent-text', '#2a45cc', '#9fb0ff'],
  accentSoft: ['--accent-soft', '#e8ecff', '#202a52'],
  up: ['--up', '#1a8754', '#3fb87f'],
  degraded: ['--degraded', '#a5670f', '#e0a63f'],
  down: ['--down', '#c8372d', '#f0746a'],
  maintenance: ['--maintenance', '#5f7085', '#9fb0c4'],
  pending: ['--pending', '#8790a2', '#7b859b'],
};

const palette = (pick) => Object.fromEntries(Object.entries(TOKENS).map(([k, v]) => [k, pick(v)]));

/** `vars` follows the dashboard theme when the SVG is inlined and falls back to light elsewhere. */
export const themes = {
  vars: palette(([name, light]) => `var(${name},${light})`),
  light: palette((v) => v[1]),
  dark: palette((v) => v[2]),
};

/** The mark on a 16 unit grid. Bars are 2 wide, gaps 1. The last bar is the live one. */
export const MARK = {
  bars: 'M1 2h2v12H1zM4 2l2 2v6L4 8zM7 5l1 1 1-1v6l-1 1-1-1zM12 2v6l-2 2V4z',
  live: 'M13 2h2v12h-2z',
};

/** The same mark drawn for a 24 pixel grid, where the 16 unit master would land on half pixels. */
export const MARK_24 = {
  bars: 'M2 3h3v18H2zM6 3l3 3v9l-3-3zM10 7l1.5 1.5L13 7v9l-1.5 1.5L10 16zM17 3v9l-3 3V6z',
  live: 'M18 3h3v18h-3z',
};

const num = (n) => String(Math.round(n * 100) / 100);

/** Moves and scales a path of absolute M, L, H, V, Q, C and Z commands or relative ones. */
export function place(d, scale, dx = 0, dy = 0) {
  let first = true;
  return d.replace(/([a-zA-Z])([^a-zA-Z]*)/g, (_, cmd, rest) => {
    const v = (rest.match(/-?\d*\.?\d+/g) ?? []).map(Number);
    const absolute = cmd === cmd.toUpperCase() || first;
    first = false;
    const out = v.map((n, i) => {
      const vertical = /v/i.test(cmd) || (!/h/i.test(cmd) && i % 2 === 1);
      return n * scale + (absolute ? (vertical ? dy : dx) : 0);
    });
    return cmd + out.map(num).join(' ');
  });
}

export const mark = (x, y, unit, bars, live) =>
  `<path fill="${bars}" d="${place(MARK.bars, unit, x, y)}"/><path fill="${live}" d="${place(MARK.live, unit, x, y)}"/>`;

export const svg = (w, h, title, body, attrs = '') =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" role="img"${attrs}>\n<title>${title}</title>\n${body.trim()}\n</svg>\n`;

/** Collects shapes and writes one path per style, in the order the styles first appear. */
export class Drawing {
  constructor(theme) {
    this.c = themes[theme];
    /** Colours for marks on an `ink` surface, where the theme is reversed. */
    this.onInk = themes[theme === 'dark' ? 'light' : 'dark'];
    this.layers = new Map();
    this.level = 0;
  }
  add(style, d) {
    const key = `${this.level}|${style}`;
    this.layers.set(key, (this.layers.get(key) ?? '') + d);
    return this;
  }
  /** Shapes added after this call are painted above everything before it. */
  raise() {
    this.level += 1;
    return this;
  }
  fill(colour, d) {
    return this.add(`fill="${this.c[colour] ?? colour}"`, d);
  }
  stroke(colour, width, d, extra = '') {
    return this.add(`fill="none" stroke="${this.c[colour] ?? colour}" stroke-width="${width}"${extra}`, d);
  }
  rect(colour, x, y, w, h) {
    return this.fill(colour, `M${num(x)} ${num(y)}h${num(w)}v${num(h)}h${num(-w)}z`);
  }
  /** A vertical bar cut at 45 degrees: the four numbers are its corner heights. */
  slice(colour, x, tl, tr, br, bl, w = 8) {
    return this.fill(colour, `M${num(x)} ${num(tl)}L${num(x + w)} ${num(tr)}V${num(br)}L${num(x)} ${num(bl)}z`);
  }
  /** A bar whose top and bottom follow a V with its point at the centre of the bar. */
  point(colour, x, top, bottom, w = 8) {
    const h = w / 2;
    return this.fill(colour, `M${num(x)} ${num(top)}l${h} ${h} ${h} ${-h}V${num(bottom)}l${-h} ${h} ${-h} ${-h}z`);
  }
  /** A 16 wide bar of 45 degree stripes. The height must be a multiple of 16. */
  hatch(colour, x, y, h) {
    let d = `M${x} ${y}h8l-8 8z`;
    for (let at = y + 16; at < y + h; at += 16) d += `M${x} ${at}l16 -16v8l-16 16z`;
    return this.fill(colour, `${d}M${x} ${y + h}l16 -16v8l-8 8z`);
  }
  /** An empty place for a bar. */
  slot(x, y, w, h, colour = 'slot') {
    return this.stroke(colour, 1.5, `M${num(x + 0.75)} ${num(y + 0.75)}h${num(w - 1.5)}v${num(h - 1.5)}h${num(1.5 - w)}z`, ' stroke-dasharray="3 2.5"');
  }
  raw(markup) {
    this.layers.set(`${this.level}|raw${this.layers.size}`, { markup });
    return this;
  }
  text(x, y, value, { size = 16, colour = 'ink', weight = 400, anchor = 'start', mono = false } = {}) {
    const family = mono ? "'IBM Plex Mono',ui-monospace,monospace" : "'Hanken Grotesk Variable','Hanken Grotesk',system-ui,sans-serif";
    const safe = value.replace(/&/g, '&amp;').replace(/</g, '&lt;');
    return this.raw(
      `<text x="${num(x)}" y="${num(y)}" font-family="${family}" font-size="${size}" font-weight="${weight}" fill="${this.c[colour]}"${anchor === 'start' ? '' : ` text-anchor="${anchor}"`}>${safe}</text>`,
    );
  }
  toString() {
    return [...this.layers].map(([key, d]) => (d.markup ? d.markup : `<path ${key.slice(key.indexOf('|') + 1)} d="${d}"/>`)).join('\n');
  }
}
