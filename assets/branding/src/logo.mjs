// Logo lockups, favicons and app icons.
import { MARK, MARK_24, mark, place, svg, themes } from './lib.mjs';
import { WORDMARK } from './wordmark.mjs';

const { light, dark } = themes;
export const LOGO_COLOURS = {
  light: [light.ink, light.accent],
  dark: ['#ffffff', dark.accent],
  'mono-black': ['#000000', '#000000'],
  'mono-white': ['#ffffff', '#ffffff'],
};
export const INK_TILE = [light.ink, '#ffffff', dark.accent];

const word = (x, y, cap, fill) => `<path fill="${fill}" d="${place(WORDMARK.d, cap / WORDMARK.cap, x, y)}"/>`;

/** Mark 60 high, capitals 44 high, centred on each other. 354 by 65. */
export function lockup(x, y, scale, [bars, live]) {
  return mark(x - 5 * scale, y - 10 * scale, 5 * scale, bars, live) + '\n' + word(x + 90 * scale, y + 8 * scale, 44 * scale, bars);
}

const shapes = {
  horizontal: (c) => [354, 65, lockup(0, 0, 1, c)],
  vertical: (c) => [240, 160, `${mark(64, -14, 7, ...c)}\n${word(0, 108, 40, c[0])}`],
  wordmark: (c) => [264, 57, word(0, 0, 44, c[0])],
  icon: (c) => [64, 64, mark(0, 0, 4, ...c)],
};
const PNG_WIDTH = { horizontal: 1416, vertical: 960, wordmark: 1056, icon: 512 };

const tile = (size, unit, radius) => {
  const [bg, bars, live] = INK_TILE;
  const at = size / 2 - 8 * unit;
  return svg(size, size, 'Monitorly', `<rect width="${size}" height="${size}"${radius ? ` rx="${radius}"` : ''} fill="${bg}"/>\n${mark(at, at, unit, bars, live)}`);
};

const FAVICON = svg(
  16,
  16,
  'Monitorly',
  `<style>.b{fill:${light.ink}}.l{fill:${light.accent}}@media(prefers-color-scheme:dark){.b{fill:#fff}.l{fill:${dark.accent}}}</style>
<path class="b" d="${MARK.bars}"/><path class="l" d="${MARK.live}"/>`,
);

export function assets() {
  const out = [];
  for (const [shape, build] of Object.entries(shapes)) {
    for (const [name, colours] of Object.entries(LOGO_COLOURS)) {
      const [w, h, body] = build(colours);
      const base = `logo/monitorly-${shape}-${name}`;
      out.push({ file: `${base}.svg`, svg: svg(w, h, 'Monitorly', body), png: [[`${base}.png`, PNG_WIDTH[shape]]] });
    }
  }
  const [ink, accent] = LOGO_COLOURS.light;
  const hinted = (view, m) => svg(view, view, 'Monitorly', `<path fill="${ink}" d="${m.bars}"/><path fill="${accent}" d="${m.live}"/>`);
  out.push(
    { file: 'icons/favicon.svg', svg: FAVICON },
    { file: 'icons/mark-16.svg', svg: hinted(16, MARK), png: [16, 32, 48].map((s) => [`icons/favicon-${s}.png`, s]) },
    { file: 'icons/mark-24.svg', svg: hinted(24, MARK_24), png: [['icons/favicon-24.png', 24]] },
    // The rounded tile is for places that show the file as it is.
    { file: 'icons/app-icon.svg', svg: tile(512, 23, 112), png: [['icons/app-icon-1024.png', 1024], ['icons/app-icon-512.png', 512], ['icons/app-icon-192.png', 192]] },
    // Full bleed, for platforms that apply their own mask. The mark stays inside the central 80 % circle.
    { file: 'icons/app-icon-maskable.svg', svg: tile(512, 22), png: [['icons/app-icon-maskable-512.png', 512], ['icons/app-icon-maskable-192.png', 192]] },
    { file: 'icons/apple-touch-icon.svg', svg: tile(180, 8), png: [['icons/apple-touch-icon.png', 180]] },
  );
  return out;
}
