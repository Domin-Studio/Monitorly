// Dashboard illustrations. Each is written three ways: following the dashboard's CSS variables,
// and with fixed light and dark colours for use in <img>.
import { Drawing, svg } from './lib.mjs';

const X = (i) => 14 + 12 * i; // 18 columns of bars across 240 units
const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => a + i);

const empty = {
  // A list of monitors whose history is still blank; the first result lands at the right edge.
  'no-monitors': ['No monitors yet', (g) => {
    [28, 68, 108].forEach((y, row) => {
      g.rect(row ? 'line' : 'ink', X(0), y + 8, 8, 8).rect(row ? 'line' : 'ink', X(1), y + 9, row === 1 ? 34 : 44, 6);
      for (const i of range(6, 17)) if (row || i < 17) g.slot(X(i), y, 8, 24, row ? 'line' : 'slot');
    });
    g.rect('accent', X(17), 28, 8, 24);
  }],
  // An unbroken history in which the bars line up as a tick.
  'no-incidents': ['No incidents', (g) => {
    const vertex = 7;
    for (const i of range(0, 17)) {
      if (i < 4 || i > 13) g.rect('line', X(i), 68, 8, 24);
      else {
        const colour = i === 13 ? 'accent' : 'ink';
        const outer = 102 - Math.abs(i - vertex) * 12;
        if (i === vertex) g.point(colour, X(i), 98, 130);
        else if (i < vertex) g.slice(colour, X(i), outer - 4, outer + 4, outer + 36, outer + 28);
        else g.slice(colour, X(i), outer + 4, outer - 4, outer + 28, outer + 36);
      }
    }
  }],
  // A page with its heading in place and every component row still open.
  'no-status-pages': ['No status pages yet', (g) => {
    g.stroke('ink', 2, 'M37 19H203V141H37zM37 35H203');
    [44, 52].forEach((x) => g.rect('ink', x, 25, 4, 4));
    g.rect('ink', 50, 47, 52, 8).rect('line', 50, 60, 32, 4);
    [76, 108].forEach((y, row) => range(0, 11).forEach((i) => {
      if (row || i < 11) g.slot(50 + 12 * i, y, 8, 20);
      else g.rect('accent', 50 + 12 * i, y, 8, 20);
    }));
  }],
  // The server on the left, places for hosts on the right, and one outbound connection.
  'no-agents': ['No agents connected', (g) => {
    g.rect('ink', 26, 44, 64, 72);
    [20, 64, 108].forEach((y, i) => {
      if (i === 1) g.stroke('accent', 2, `M159 ${y + 1}h54v30h-54z`);
      else g.slot(158, y, 56, 32);
      range(0, 2).forEach((k) => g.rect(i === 1 ? 'accent' : 'line', 168 + k * 12, y + 10, 8, 12));
    });
    g.stroke('slot', 1.5, 'M158 36H138L120 54V64H90M158 124H138L120 106V96H90', ' stroke-dasharray="3 2.5"');
    g.stroke('accent', 2, 'M158 80H95M103 72l-8 8 8 8');
    g.raise().fill('surface', markAt(40, 62, 2.25));
  }],
  // A bell cut into bars, the clapper waiting for something to say.
  'no-notifications': ['No notifications', (g) => {
    const half = [[1, 26, 26], [2, 36, 28], [3, 54, 46], [4, 104, 96]];
    g.rect('ink', 116, 18, 8, 94);
    for (const [k, outer, inner] of half) {
      g.slice('ink', 116 - 12 * k, outer, inner, 112, 112).slice('ink', 116 + 12 * k, inner, outer, 112, 112);
    }
    g.rect('accent', 104, 120, 8, 8).slice('accent', 116, 120, 120, 136, 136).rect('accent', 128, 120, 8, 8);
    range(0, 3).forEach((i) => g.rect('line', X(i), 100, 8, 12).rect('line', X(17 - i), 100, 8, 12));
  }],
  // A module held above the three slots it fits.
  'no-plugins': ['No plugins installed', (g) => {
    g.fill('accent', 'M84 18H144L156 30V54H84z');
    [96, 116, 136].forEach((x) => g.rect('accent', x, 54, 8, 20));
    g.fill('ink', 'M48 96H94V120H106V96H114V120H126V96H134V120H146V96H192V144H48z');
    [100, 120, 140].forEach((x) => g.stroke('slot', 1.5, `M${x} 78V92`, ' stroke-dasharray="3 2.5"'));
  }],
  // A lens over the history, with nothing underneath it.
  'no-search-results': ['No results', (g) => {
    for (const i of range(0, 17)) {
      const x = X(i);
      if (x + 8 < 66 || x > 158) g.rect('line', x, 56, 8, 40);
      else if (x > 76 && x + 8 < 148) g.slot(x, 56, 8, 40);
    }
    g.stroke('ink', 8, 'M95 34H129L153 58V92L129 116H95L71 92V58z');
    g.fill('accent', 'M141.5 112.5L149.5 104.5L187 142L179 150z');
  }],
};

function markAt(x, y, u) {
  const p = (gx, gy) => `${x + gx * u} ${y + gy * u}`;
  const poly = (...pts) => `M${pts.map(([a, b]) => p(a, b)).join('L')}z`;
  return (
    poly([1, 2], [3, 2], [3, 14], [1, 14]) +
    poly([4, 2], [6, 4], [6, 10], [4, 8]) +
    poly([7, 5], [8, 6], [9, 5], [9, 11], [8, 12], [7, 11]) +
    poly([12, 2], [12, 8], [10, 10], [10, 4]) +
    poly([13, 2], [15, 2], [15, 14], [13, 14])
  );
}

// Status: five bars, 16 wide with 8 between them. Shape carries the meaning, colour repeats it.
const S = (i) => 24 + 24 * i;
const status = {
  operational: ['Operational', (g) => range(0, 4).forEach((i) => g.rect('up', S(i), 16, 16, 64))],
  degraded: ['Degraded', (g) => {
    range(0, 2).forEach((i) => g.rect('line', S(i), 16, 16, 64));
    g.slice('degraded', S(3), 28, 44, 80, 80, 16).slice('degraded', S(4), 52, 52, 80, 80, 16);
  }],
  down: ['Down', (g) => {
    range(0, 3).forEach((i) => g.rect('line', S(i), 16, 16, 64));
    g.slice('down', S(4), 16, 16, 34, 50, 16).slice('down', S(4) + 6, 62, 46, 80, 80, 16);
  }],
  maintenance: ['Under maintenance', (g) => {
    for (const i of [0, 4]) g.rect('line', S(i), 16, 16, 64);
    for (const i of [1, 2, 3]) g.hatch('maintenance', S(i), 16, 64);
  }],
  pending: ['Waiting for the first result', (g) => {
    range(0, 4).forEach((i) => g.slot(S(i), 16, 16, 64, 'pending'));
    g.rect('pending', S(4) + 4, 44, 8, 8);
  }],
};

// Numerals sliced like the mark: four columns, 96 high, cut at 45 degrees where a curve would be.
const digits = {
  0: (g, x, y, fill) => {
    g.slice(fill[0], x, y + 8, y, y + 96, y + 88);
    for (const k of [1, 2]) g.rect(fill[k], x + 12 * k, y, 8, 18).rect(fill[k], x + 12 * k, y + 78, 8, 18);
    g.slice(fill[3], x + 36, y, y + 8, y + 88, y + 96);
  },
  4: (g, x, y, fill) => {
    g.slice(fill[0], x, y, y, y + 74, y + 66);
    for (const k of [1, 2]) g.rect(fill[k], x + 12 * k, y + 56, 8, 18);
    g.rect(fill[3], x + 36, y, 8, 96);
  },
  5: (g, x, y, fill) => {
    g.rect(fill[0], x, y, 8, 54).slice(fill[0], x, y + 78, y + 78, y + 96, y + 88);
    for (const k of [1, 2]) for (const top of [0, 36, 78]) g.rect(fill[k], x + 12 * k, y + top, 8, 18);
    g.rect(fill[3], x + 36, y, 8, 18).slice(fill[3], x + 36, y + 36, y + 44, y + 88, y + 96);
  },
};
const INK = ['ink', 'ink', 'ink', 'ink'];
const errors = {
  // The middle digit is only an empty place: the page is not there.
  404: ['404: page not found', (g) => {
    digits[4](g, 34, 32, INK);
    g.stroke('slot', 1.5, 'M106 32.75H134L141.25 40V120L134 127.25H106L98.75 120V40zM108 48H132V112H108z', ' stroke-dasharray="4 3"');
    digits[4](g, 162, 32, ['ink', 'ink', 'ink', 'accent']);
  }],
  // The last bar has snapped along the 45 degree cut.
  500: ['500: something broke on the server', (g) => {
    digits[5](g, 34, 32, INK);
    digits[0](g, 98, 32, INK);
    g.slice('ink', 162, 40, 32, 128, 120);
    for (const x of [174, 186]) g.rect('ink', x, 32, 8, 18).rect('ink', x, 110, 8, 18);
    g.slice('accent', 198, 32, 40, 72, 80).slice('accent', 206, 88, 80, 120, 128);
  }],
  // Browser and server, with the line between them cut.
  offline: ['Offline: the server cannot be reached', (g) => {
    g.stroke('ink', 2, 'M15 47H89V113H15zM15 59H89');
    range(0, 3).forEach((i) => g.slot(24 + 12 * i, 72, 8, 28));
    g.rect('ink', 168, 40, 56, 80);
    g.stroke('ink', 2, 'M90 80H108').stroke('accent', 2, 'M150 80H168');
    g.slice('ink', 108, 60, 60, 92, 100).slice('accent', 142, 68, 60, 100, 100);
    g.stroke('slot', 1.5, 'M120 80H140', ' stroke-dasharray="3 2.5"');
    g.raise();
    range(0, 2).forEach((i) => g.rect('surface', 180 + 12 * i, 56, 8, 28));
  }],
  // One bar lifted out of the row for replacement.
  maintenance: ['Maintenance in progress', (g) => {
    for (const i of range(0, 17)) if (i !== 11) g.rect('ink', X(i), 92, 8, 48);
    g.slot(X(11), 92, 8, 48);
    g.stroke('ink', 2, 'M50 92V19M66 92V19M49 20H190M50 36L66 20M50 52L66 36M50 68L66 52M50 84L66 68M82 20L66 36').stroke('ink', 2, 'M150 20V32');
    g.rect('accent', X(11), 32, 8, 48);
  }],
};

const PNG_SCALE = 4;
export function assets() {
  const out = [];
  const write = (folder, w, h, set) => {
    for (const [name, [title, draw]] of Object.entries(set)) {
      for (const theme of ['vars', 'light', 'dark']) {
        const g = new Drawing(theme);
        draw(g);
        const base = `illustrations/${folder}/${name}${theme === 'vars' ? '' : `-${theme}`}`;
        out.push({ file: `${base}.svg`, svg: svg(w, h, title, g.toString()), theme, png: theme === 'vars' ? [] : [[`${base}.png`, w * PNG_SCALE]] });
      }
    }
  };
  write('empty', 240, 160, empty);
  write('status', 160, 96, status);
  write('error', 240, 160, errors);
  return out;
}
