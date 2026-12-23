// Hero, banner, social preview, pattern and feature graphics.
import { readFileSync } from 'node:fs';
import { Drawing, MARK, place, svg, themes } from './lib.mjs';
import { LOGO_COLOURS, lockup } from './logo.mjs';

const outlines = JSON.parse(readFileSync(new URL('./outlines.json', import.meta.url), 'utf8'));
const range = (n) => Array.from({ length: n }, (_, i) => i);
const line = (key, x, y, size, fill) => `<path fill="${fill}" d="${place(outlines[key].d, size / 1000, x, y)}"/>`;

/**
 * A wall of uptime strips: every cell is one day of one monitor. Darker days spell the mark.
 * `unit` must be a multiple of 12 so the edges of the mark fall between bars.
 */
function wall(theme, id, { x, y, w, h, markX, markY, unit }) {
  const c = themes[theme];
  const idle = theme === 'dark' ? c.surface2 : c.hair;
  const tile = (name, fill) =>
    `<pattern id="${id}-${name}" width="12" height="${unit}" x="${markX}" y="${markY}" patternUnits="userSpaceOnUse"><path fill="${fill}" d="M0 0h8v${unit - 6}H0z"/></pattern>`;
  return `<defs>${tile('idle', idle)}${tile('bars', theme === 'dark' ? '#ffffff' : c.ink)}${tile('live', c.accent)}</defs>
<path fill="url(#${id}-idle)" d="M${x} ${y}h${w}v${h}h${-w}z"/>
<path fill="${theme === 'dark' ? c.bg : c.surface}" d="${place(MARK.bars + MARK.live, unit, markX, markY)}"/>
<path fill="url(#${id}-bars)" d="${place(MARK.bars, unit, markX, markY)}"/>
<path fill="url(#${id}-live)" d="${place(MARK.live, unit, markX, markY)}"/>`;
}

const ground = (theme, w, h) => `<path fill="${theme === 'dark' ? themes.dark.bg : themes.light.surface}" d="M0 0h${w}v${h}H0z"/>`;

const hero = (theme) =>
  svg(1584, 720, 'A wall of uptime history in which the Monitorly mark appears', `${ground(theme, 1584, 720)}\n${wall(theme, `hero-${theme}`, { x: 0, y: 0, w: 1584, h: 720, markX: 408, markY: -24, unit: 48 })}`);

const banner = (theme) =>
  svg(1280, 320, 'Monitorly: uptime, heartbeats and status pages on your own server', [
    ground(theme, 1280, 320),
    wall(theme, `banner-${theme}`, { x: 812, y: 0, w: 468, h: 320, markX: 860, markY: -32, unit: 24 }),
    lockup(64, 80, 1.3, LOGO_COLOURS[theme]),
    line('tagline1', 64, 210, 30, themes[theme].ink2),
    line('tagline2', 64, 248, 30, themes[theme].ink2),
  ].join('\n'));

const social = () =>
  svg(1280, 640, 'Monitorly: uptime, heartbeats and status pages on your own server', [
    ground('dark', 1280, 640),
    wall('dark', 'social', { x: 702, y: 0, w: 578, h: 640, markX: 690, markY: 32, unit: 36 }),
    lockup(80, 170, 1.6, LOGO_COLOURS.dark),
    line('tagline1', 80, 350, 33, themes.dark.ink),
    line('tagline2', 80, 392, 33, themes.dark.ink),
    line('facts', 80, 470, 24, themes.dark.slot),
  ].join('\n'));

/** Repeats seamlessly: five bars of the mark, three idle ones, the next row half a tile along. */
function pattern(theme) {
  const g = new Drawing(theme);
  const col = (i) => ((i % 8) + 8) % 8 * 12 + 2;
  for (const [row, shift] of [[8, 0], [72, 4]]) {
    const x = (i) => col(i + shift);
    for (const i of [0, 4, 5, 6, 7]) g.rect('hair', x(i), row, 8, 48);
    g.slice('hair', x(1), row, row + 8, row + 32, row + 24);
    g.point('hair', x(2), row + 12, row + 36);
    g.slice('hair', x(3), row + 8, row, row + 24, row + 32);
  }
  return svg(96, 128, 'Monitorly pattern', g.toString());
}

/** A bar broken along the 45 degree cut. */
const broken = (g, x, y, h, w = 8) => {
  const mid = y + h / 2;
  g.slice('down', x, y, y, mid - w / 2 - 2, mid + w / 2 - 2, w).slice('down', x, mid + w / 2 + 2, mid - w / 2 + 2, y + h, y + h, w);
};

const label = { size: 14, colour: 'ink2', weight: 500 };
const features = {
  checks: ['Checks for every layer', (g) => {
    const shape = [[3, 5, 4, 6], [2, 2, 3, 2], [4, 3, 4, 5], [6, 4, 5, 4], [3, 3, 2, 3], [5, 7, 6, 5]];
    ['http', 'tcp', 'ping', 'dns', 'tls', 'database'].forEach((kind, r) => {
      const base = 58 + 46 * r;
      g.text(20, base, kind, { size: 14, colour: 'ink2', mono: true });
      for (const i of range(28)) {
        const h = 6 + shape[r][(i * 3 + r) % 4] * 3 + ((i * 7 + r * 5) % 4) * 1.5;
        g.rect(i === 27 ? 'accent' : i > 19 ? 'ink' : 'line', 126 + 12 * i, base - h, 8, h);
      }
    });
  }],
  heartbeats: ['Heartbeats notice the job that never ran', (g) => {
    range(5).forEach((i) => g.rect(i < 3 ? 'line' : 'ink', 24 + 64 * i, 104, 16, 96));
    g.slot(344, 104, 16, 96);
    for (const x of [376, 400]) g.hatch('degraded', x, 104, 96);
    broken(g, 440, 104, 96, 16);
    g.stroke('hair', 2, 'M24 217H456');
    g.text(24, 246, 'Received', label).text(352, 84, 'Expected', { ...label, anchor: 'middle' });
    g.text(396, 246, 'Grace', { ...label, anchor: 'middle' }).text(456, 84, 'Missed', { ...label, anchor: 'end' });
  }],
  locations: ['Several locations agree before anything is down', (g) => {
    const faults = [[17, 18, 19], [6, 17, 18, 19], [18, 19]];
    const strip = (y, h, bad, good) => range(26).forEach((i) => (bad.includes(i) ? broken(g, 148 + 12 * i, y, h) : g.rect(good, 148 + 12 * i, y, 8, h)));
    ['Main server', 'Agent, Oslo', 'Agent, Lagos'].forEach((name, r) => {
      g.text(20, 57 + 56 * r, name, label);
      strip(36 + 56 * r, 32, faults[r], 'line');
    });
    g.stroke('hair', 2, 'M20 209H456');
    g.text(20, 261, 'Majority', { ...label, colour: 'ink', weight: 650 });
    strip(232, 48, [17, 18, 19], 'ink');
  }],
  'status-pages': ['A status page built from blocks', (g) => {
    g.stroke('ink', 2, 'M85 25H395V295H85zM85 45H395');
    [94, 104].forEach((x) => g.rect('ink', x, 32, 6, 6));
    g.rect('ink', 108, 64, 88, 12);
    g.rect('up', 108, 92, 264, 28);
    g.raise().fill('surface', 'M120 105l3 -3 5 5 9 -9 3 3 -12 12z').rect('surface', 150, 103, 96, 6);
    const row = (x, y, colour) => {
      g.rect(colour, x, y, 56, 6);
      range(22).forEach((i) => g.rect(colour, x + 12 * i, y + 14, 8, 24));
    };
    row(108, 136, 'line');
    g.stroke('slot', 1.5, 'M108.75 192.75H371.25V229.25H108.75z', ' stroke-dasharray="3 2.5"');
    row(108, 244, 'line');
    g.raise().fill('surface', 'M145 181H433V243H145z').stroke('accent', 2, 'M145 181H433V243H145z');
    row(158, 192, 'accent');
  }],
  alerts: ['One outage reaches the right channels', (g) => {
    range(36).forEach((i) => (i > 27 && i < 31 ? broken(g, 26 + 12 * i, 28, 56) : g.rect(i > 30 ? 'ink' : 'line', 26 + 12 * i, 28, 8, 56)));
    const names = ['Email', 'Slack', 'Discord', 'Telegram', 'Teams', 'Webhook'];
    g.stroke('accent', 2, 'M378 92V128M65 128H415');
    names.forEach((name, i) => {
      const x = 65 + 70 * i;
      g.stroke('accent', 2, `M${x} 127V160M${x - 7} 153l7 7 7 -7`);
      g.rect('ink', x - 28, 172, 56, 72);
      g.text(x, 270, name, { ...label, anchor: 'middle' });
      g.raise();
      g.rect('surface', x - 16, 190, 32, 4).rect('surface', x - 16, 200, 32, 4).rect('surface', x - 16, 210, 18, 4);
    });
  }],
  plugins: ['A plugin gets only the connections it was granted', (g) => {
    g.stroke('slot', 1.5, 'M57 33H423V165H57z', ' stroke-dasharray="6 4"');
    g.fill('accent', 'M112 72H352L368 88V136H112z');
    g.rect('ink', 56, 224, 368, 64);
    [152, 208, 264].forEach((x) => g.rect('accent', x, 136, 16, 88));
    g.rect('accent', 320, 136, 16, 20);
    g.slot(320, 172, 16, 52);
    g.text(72, 54, 'Sandbox', label);
    g.raise().text(136, 110, 'plugin.wasm', { size: 16, colour: 'surface', mono: true });
    g.text(80, 262, 'Host functions', { size: 16, colour: 'surface', weight: 600 });
    g.text(348, 203, 'Not granted', { ...label });
    g.text(140, 203, 'Granted', { ...label, anchor: 'end' });
  }],
};

export function assets() {
  const out = [];
  for (const theme of ['light', 'dark']) {
    out.push(
      { file: `website/hero-${theme}.svg`, svg: hero(theme), png: [[`website/hero-${theme}.png`, 1584]] },
      { file: `readme/banner-${theme}.svg`, svg: banner(theme), png: [[`readme/banner-${theme}.png`, 2560]] },
      { file: `website/pattern-${theme}.svg`, svg: pattern(theme), png: [[`website/pattern-${theme}.png`, 192]] },
    );
    for (const [name, [title, draw]] of Object.entries(features)) {
      const g = new Drawing(theme);
      draw(g);
      out.push({ file: `website/feature-${name}-${theme}.svg`, svg: svg(480, 320, title, g.toString()), png: [[`website/feature-${name}-${theme}.png`, 1440]] });
    }
  }
  out.push({ file: 'social/github-social-preview.svg', svg: social(), png: [['social/github-social-preview.png', 1280]] });
  return out;
}
