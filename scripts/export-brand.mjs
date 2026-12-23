#!/usr/bin/env node
// Rebuilds everything under assets/branding from assets/branding/src and copies the web icons into
// the dashboard.
//
//   node scripts/export-brand.mjs            write SVGs, PNGs and icons
//   node scripts/export-brand.mjs --check    fail when a committed SVG differs from its source
//
// PNG export uses Playwright from apps/dashboard. Set BRAND_CHROMIUM to a Chromium or Chrome binary
// when Playwright's own browser is not installed.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const brand = join(root, 'assets', 'branding');
const dashboard = join(root, 'apps', 'dashboard');
const modules = ['logo', 'illustrations', 'website', 'diagrams'];

const assets = [];
for (const name of modules) assets.push(...(await import(pathToFileURL(join(brand, 'src', `${name}.mjs`)))).assets());

if (process.argv.includes('--check')) {
  const stale = [];
  for (const { file, svg } of assets) {
    if (svg && (await readFile(join(brand, file), 'utf8').catch(() => '')).replace(/\r\n/g, '\n') !== svg) stale.push(file);
  }
  if (stale.length) {
    console.error(`Out of date, run node scripts/export-brand.mjs:\n  ${stale.join('\n  ')}`);
    process.exit(1);
  }
  console.log(`${assets.length} brand files are up to date.`);
  process.exit(0);
}

const write = async (path, data) => {
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, data);
};

const { chromium } = createRequire(join(dashboard, 'package.json'))('@playwright/test');
const browser = await chromium.launch(process.env.BRAND_CHROMIUM ? { executablePath: process.env.BRAND_CHROMIUM } : {});
const page = await browser.newPage();

// Diagram labels are live text, so the exporter loads the product's fonts.
const face = async (family, weight, file) =>
  `@font-face{font-family:'${family}';font-weight:${weight};src:url(data:font/woff2;base64,${await readFile(join(dashboard, 'node_modules', file), 'base64')})}`;
const fonts = (
  await Promise.all([
    face('Hanken Grotesk Variable', '100 900', '@fontsource-variable/hanken-grotesk/files/hanken-grotesk-latin-wght-normal.woff2'),
    face('IBM Plex Mono', '400', '@fontsource/ibm-plex-mono/files/ibm-plex-mono-latin-400-normal.woff2'),
  ])
).join('');

async function rasterise(svg, width, background) {
  const [, w, h] = svg.match(/viewBox="0 0 ([\d.]+) ([\d.]+)"/).map(Number);
  const height = Math.round((width * h) / w);
  await page.setViewportSize({ width, height });
  await page.setContent(`<style>${fonts}html,body{margin:0;background:${background ?? 'transparent'}}svg{display:block;width:${width}px;height:${height}px}</style>${svg}`);
  await page.evaluate(() => document.fonts.ready);
  return page.screenshot({ omitBackground: !background });
}

/** Packs PNG images into an .ico container. */
function ico(images) {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(({ size, data }, i) => {
    const at = 6 + 16 * i;
    header.writeUInt8(size, at);
    header.writeUInt8(size, at + 1);
    header.writeUInt16LE(1, at + 4);
    header.writeUInt16LE(32, at + 6);
    header.writeUInt32LE(data.length, at + 8);
    header.writeUInt32LE(offset, at + 12);
    offset += data.length;
  });
  return Buffer.concat([header, ...images.map((i) => i.data)]);
}

const pngs = new Map();
for (const { file, svg, png = [], background } of assets) {
  if (file) await write(join(brand, file), svg);
  for (const [name, width] of png) {
    const data = await rasterise(svg, width, background);
    pngs.set(name, data);
    await write(join(brand, name), data);
  }
}
await browser.close();

const favicon = ico([16, 24, 32, 48].map((size) => ({ size, data: pngs.get(`icons/favicon-${size}.png`) })));
await write(join(brand, 'icons', 'favicon.ico'), favicon);

const manifest = {
  name: 'Monitorly',
  short_name: 'Monitorly',
  start_url: '/',
  display: 'standalone',
  background_color: '#f6f7f9',
  theme_color: '#131722',
  icons: [
    { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
    { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
  ],
};
const site = join(dashboard, 'public');
await write(join(site, 'favicon.svg'), assets.find((a) => a.file === 'icons/favicon.svg').svg);
await write(join(site, 'favicon.ico'), favicon);
await write(join(site, 'apple-touch-icon.png'), pngs.get('icons/apple-touch-icon.png'));
await write(join(site, 'icon-192.png'), pngs.get('icons/app-icon-192.png'));
await write(join(site, 'icon-512.png'), pngs.get('icons/app-icon-512.png'));
await write(join(site, 'site.webmanifest'), JSON.stringify(manifest, null, 2) + '\n');

console.log(`Wrote ${assets.length} SVG and ${pngs.size} PNG files.`);
