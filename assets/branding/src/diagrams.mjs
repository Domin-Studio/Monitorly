// Documentation diagrams. Labels are live text so they stay searchable and translatable.
import { Drawing, mark, svg } from './lib.mjs';

const range = (n) => Array.from({ length: n }, (_, i) => i);
const TITLE = { size: 17, weight: 650 };
const NOTE = { size: 14, colour: 'ink2' };

const frame = (g, colour, x, y, w, h, width = 2) => g.stroke(colour, width, `M${x} ${y}h${w}v${h}h${-w}z`);

/** A labelled box: heading, then one or two lines of detail. */
function box(g, x, y, w, h, title, notes = [], { fill = 'surface', line = 'line' } = {}) {
  g.rect(fill, x, y, w, h);
  frame(g, line, x, y, w, h, 1.5);
  const top = y + h / 2 - (notes.length * 20) / 2 + 6;
  g.raise().text(x + 16, top, title, TITLE);
  notes.forEach((n, i) => g.text(x + 16, top + 21 + 19 * i, n, NOTE));
}

/** An orthogonal line through the points with an arrowhead at the end. */
function arrow(g, points, colour = 'ink', dashed = false) {
  const [[ax, ay], [bx, by]] = points.slice(-2);
  const dx = Math.sign(bx - ax), dy = Math.sign(by - ay);
  g.stroke(colour, 2, `M${points.map((p) => p.join(' ')).join('L')}`, dashed ? ' stroke-dasharray="5 4"' : '');
  g.stroke(colour, 2, `M${bx - 7 * dx - 7 * dy} ${by - 7 * dy - 7 * dx}L${bx} ${by}L${bx - 7 * dx + 7 * dy} ${by - 7 * dy + 7 * dx}`);
}

const header = (g, x, y, w, title) => {
  g.rect('ink', x, y, w, 44);
  g.raise().raw(mark(x + 12, y + 6, 2, g.c.surface, g.onInk.accent));
  g.text(x + 56, y + 28, title, { size: 17, weight: 650, colour: 'surface' });
};

const broken = (g, x, y, h) => g.slice('down', x, y, y, y + h / 2 - 10, y + h / 2 + 6, 16).slice('down', x, y + h / 2 + 10, y + h / 2 - 6, y + h, y + h, 16);

const diagrams = {
  architecture: [1200, 744, 'Monitorly architecture: one server process, one SQL database, optional agents', (g) => {
    frame(g, 'ink', 320, 24, 560, 576);
    header(g, 320, 24, 560, 'Monitorly server, one Rust process');

    box(g, 344, 92, 152, 484, 'HTTP', ['Dashboard', 'REST API', 'Live updates', 'Status pages', 'Heartbeat API', 'Agent endpoint']);

    const modules = [
      ['Scheduler', 'Runs checks, or hands them to agents'],
      ['Engine', 'Status, quorum, incidents and events'],
      ['Notification queue', 'Rules, retries and the delivery log'],
      ['Provider poller', 'Cloud and SaaS status feeds'],
      ['WebAssembly plugin host', 'Adds checks, channels, feeds and widgets'],
    ];
    const y = (i) => 92 + 100 * i;
    modules.forEach(([t, n], i) => box(g, 560, y(i), 296, 84, t, [n]));
    arrow(g, [[708, 176], [708, 190]]);
    arrow(g, [[708, 276], [708, 290]]);
    arrow(g, [[498, 220], [558, 220]]);
    arrow(g, [[558, 248], [498, 248]]);

    const left = [
      ['Browsers', 'Dashboard and API', 'HTTPS'],
      ['Visitors', 'Public status pages', 'HTTPS'],
      ['Scheduled jobs', 'Send heartbeats', 'HTTPS'],
      ['Agents', 'Dial out from your hosts', 'WebSocket'],
    ];
    [0, 1, 2.5, 4].forEach((row, i) => {
      const [title, note, via] = left[i];
      const top = y(row);
      const colour = i === 3 ? 'accent' : 'ink';
      box(g, 24, top, 192, 84, title, [note], { line: i === 3 ? 'accent' : 'line' });
      arrow(g, [[217, top + 42], [342, top + 42]], colour);
      g.text(268, top + 33, via, { size: 13, colour: i === 3 ? 'accentText' : 'ink2', anchor: 'middle' });
    });

    box(g, 984, y(0), 192, 84, 'Your services', ['HTTP, TCP, DNS, TLS, …']);
    box(g, 984, y(2), 192, 84, 'Channels', ['Email, chat, webhooks']);
    box(g, 984, y(3), 192, 84, 'Provider feeds', ['Public status pages']);
    [[0, 'Checks'], [2, 'Alerts'], [3, 'Polls']].forEach(([row, t]) => {
      arrow(g, [[857, y(row) + 42], [982, y(row) + 42]]);
      g.text(932, y(row) + 33, t, { size: 13, colour: 'ink2', anchor: 'middle' });
    });

    arrow(g, [[600, 602], [600, 646]]);
    box(g, 320, 648, 560, 72, 'SQL database', ['SQLite, PostgreSQL, MySQL or MariaDB']);
  }],

  'heartbeat-flow': [1200, 500, 'Heartbeat flow: a job reports each run, and a missing report raises an alert after the grace period', (g) => {
    const at = (i) => 212 + 192 * i;
    const lanes = [[60, 'Your job'], [196, 'Monitorly'], [368, 'Events']];
    lanes.forEach(([y, t]) => g.text(24, y + 38, t, TITLE));
    g.stroke('hair', 2, 'M24 160H1176M24 332H1176');
    range(5).forEach((i) => g.stroke('line', 1.5, `M${at(i)} 40V452`, ' stroke-dasharray="3 5"'));
    range(5).forEach((i) => g.text(at(i), 28, 'Expected', { ...NOTE, anchor: 'middle' }));

    g.raise();
    for (const i of [0, 1, 4]) {
      g.rect('ink', at(i), 72, 64, 40);
      arrow(g, [[at(i), 112], [at(i), 206]], 'ink');
      arrow(g, [[at(i) + 64, 112], [at(i) + 64, 206]], 'accent');
      g.text(at(i) + 8, 146, '/start', { size: 13, colour: 'ink2', mono: true });
      g.text(at(i) + 72, 146, '/success', { size: 13, colour: 'accentText', mono: true });
    }
    g.stroke('slot', 1.5, `M${at(2)} 72.75h64v38.5h-64z`, ' stroke-dasharray="3 2.5"').text(at(2) + 8, 138, 'The job never ran', NOTE);
    g.stroke('slot', 1.5, `M${at(3)} 72.75h64v38.5h-64z`, ' stroke-dasharray="3 2.5"');

    const top = 212, h = 80;
    for (let x = at(0); x < 1160; x += 24) {
      const missed = at(2) + 72, back = at(4) + 48;
      if (x >= at(2) && x < missed) g.hatch('degraded', x, top, h);
      else if (x >= missed && x < back) broken(g, x, top, h);
      else g.rect(x >= back ? 'ink' : 'line', x, top, 16, h);
    }
    g.text(at(0) + 8, 318, 'Up', NOTE).text(at(2) + 8, 318, 'Grace', NOTE).text(at(2) + 72, 318, 'Down', NOTE).text(at(4) + 48, 318, 'Up', NOTE);

    const event = (x, name, note) => {
      g.rect('surface', x, 384, 208, 68);
      frame(g, 'line', x, 384, 208, 68, 1.5);
      g.raise().text(x + 14, 412, name, { size: 14, mono: true }).text(x + 14, 435, note, NOTE);
    };
    arrow(g, [[at(2) + 80, 326], [at(2) + 80, 382]]);
    arrow(g, [[at(4) + 56, 326], [at(4) + 56, 382]]);
    event(at(2) + 72, 'heartbeat.missed', 'Sent to your channels');
    event(968, 'monitor.up', 'Recovery is sent too');
    g.text(24, 484, 'A job may also call /fail, or report a non-zero exit code, to raise the alert at once.', NOTE);
  }],

  'distributed-monitoring': [1200, 560, 'Distributed monitoring: agents dial out to the server, run checks locally and return results', (g) => {
    frame(g, 'ink', 24, 24, 424, 512);
    header(g, 24, 24, 424, 'Monitorly server');
    box(g, 48, 92, 376, 76, 'Owns the schedule', ['Agents run only the checks they are handed']);
    g.text(48, 208, 'Results for one monitor', TITLE);
    const bad = [[9, 10], [3, 9, 10], []];
    const strip = (y, height, faults, colour) => range(11).forEach((i) => (faults.includes(i) ? broken(g, 164 + 24 * i, y, height) : g.rect(colour, 164 + 24 * i, y, 16, height)));
    ['Main server', 'Agent A', 'Agent B'].forEach((t, r) => {
      g.text(48, 247 + 52 * r, t, NOTE);
      strip(226 + 52 * r, 32, bad[r], 'line');
    });
    g.stroke('hair', 2, 'M48 385H424');
    g.text(48, 431, 'Majority', { ...TITLE, size: 16 });
    strip(402, 48, [9, 10], 'ink');
    g.text(48, 486, 'Quorum is set per monitor: any, majority or all', NOTE).text(48, 506, 'locations must agree before it is down.', NOTE);

    const sites = [
      [24, 'Office network', 'Agent A', 'Internal web app, printers, VPN'],
      [208, 'Another region', 'Agent B', 'Public site, seen from elsewhere'],
      [392, 'Private host', 'Agent C', 'Containers, processes, disk, memory'],
    ];
    sites.forEach(([y, place, name, targets]) => {
      g.stroke('slot', 1.5, `M680.75 ${y + 0.75}H1175.25V${y + 143.25}H680.75z`, ' stroke-dasharray="6 4"');
      g.text(700, y + 28, place, NOTE);
      box(g, 700, y + 44, 136, 76, name, ['Local policy'], { line: 'accent' });
      box(g, 900, y + 44, 256, 76, 'Checked here', [targets]);
      arrow(g, [[837, y + 82], [898, y + 82]]);
      arrow(g, [[698, y + 82], [450, y + 82]], 'accent');
    });
    g.text(565, 92, 'Outbound WebSocket', { size: 14, colour: 'accentText', anchor: 'middle' });
    g.text(565, 128, 'No open ports', { ...NOTE, anchor: 'middle' });
    g.text(565, 276, 'Checks in, results out', { size: 14, colour: 'accentText', anchor: 'middle' });
    g.text(565, 312, 'Over the same connection', { ...NOTE, anchor: 'middle' });
    g.text(565, 460, 'Host metrics', { size: 14, colour: 'accentText', anchor: 'middle' });
    g.text(565, 496, 'Every 30 seconds', { ...NOTE, anchor: 'middle' });
  }],

  'plugin-sandbox': [1200, 540, 'Plugin sandbox: a package is inspected, an administrator grants permissions, and the module reaches only what was granted', (g) => {
    box(g, 24, 24, 256, 96, 'Plugin package', ['Manifest, WebAssembly', 'module and signature']);
    arrow(g, [[152, 121], [152, 166]]);
    box(g, 24, 168, 256, 96, 'Inspect', ['Compatibility and trust:', 'verified, signed or unsigned']);
    arrow(g, [[152, 265], [152, 310]]);
    box(g, 24, 312, 256, 96, 'Consent', ['An administrator grants', 'each permission']);
    arrow(g, [[281, 360], [350, 360], [350, 232], [406, 232]]);

    frame(g, 'ink', 384, 24, 792, 492);
    header(g, 384, 24, 792, 'Monitorly server');
    g.stroke('slot', 1.5, 'M408.75 92.75H1151.25V292.25H408.75z', ' stroke-dasharray="6 4"');
    g.text(428, 120, 'WebAssembly sandbox', { ...NOTE, weight: 600 });
    g.fill('accent', 'M428 140H1112L1132 160V244H428z');
    g.raise().text(452, 182, 'plugin.wasm', { size: 18, colour: 'surface', mono: true });
    g.text(452, 210, 'Monitor types, channels, provider feeds, widgets, status page blocks', { size: 15, colour: 'surface' });

    [508, 696].forEach((x) => g.rect('accent', x, 244, 16, 140));
    g.rect('accent', 884, 244, 16, 24).slot(884, 284, 16, 100);
    g.rect('accent', 1056, 244, 16, 140);
    g.raise();
    g.text(536, 340, 'Granted', NOTE).text(724, 340, 'Granted', NOTE).text(912, 340, 'Not granted', NOTE).text(1084, 340, 'Granted', NOTE);
    g.rect('ink', 408, 384, 744, 44);
    g.raise().text(428, 412, 'Host functions: the only way out of the sandbox', { size: 16, colour: 'surface', weight: 600 });
    g.text(428, 462, 'HTTP requests reach only the granted hosts. Private addresses need a permission of their own.', NOTE);
    g.text(428, 484, 'What the module returns is data: Monitorly draws the widgets, and no plugin code runs in the browser.', NOTE);
  }],
};

export function assets() {
  return ['light', 'dark'].flatMap((theme) =>
    Object.entries(diagrams).map(([name, [w, h, title, draw]]) => {
      const g = new Drawing(theme);
      g.rect(theme === 'light' ? 'surface' : 'bg', 0, 0, w, h).raise();
      draw(g);
      return { file: `docs/${name}-${theme}.svg`, svg: svg(w, h, title, g.toString()), png: [[`docs/${name}-${theme}.png`, w * 2]] };
    }),
  );
}
