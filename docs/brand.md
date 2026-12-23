# Monitorly brand guide

Everything here is drawn from source in `assets/branding/src` and exported with `node scripts/export-brand.mjs`.

## The idea

The most familiar picture in uptime monitoring is the strip of vertical bars, one per check, with the newest on the right.
The Monitorly mark is five of those bars cut so that together they form an M. The last bar is cobalt: it is the live one.

Three rules follow, and every graphic in the project obeys them:

1. Bars are vertical, and twice as wide as the gap between them.
2. Every angle is 45 degrees. There are no curves or gradients outside the lettering.
3. Cobalt marks one thing: what is live, new or next.

## Logo

| Version | Use it for |
|---|---|
| `monitorly-horizontal-*` | The default: headers, documentation, partner pages |
| `monitorly-vertical-*` | Square or narrow spaces, posters, slides |
| `monitorly-wordmark-*` | Places where the mark already appears nearby |
| `monitorly-icon-*` | Avatars, small spaces, places that already say Monitorly |

Each comes in four colourings. `light` is for light backgrounds, `dark` for dark ones. `mono-black` and `mono-white` are for
single-colour printing, engraving and busy backgrounds.

**Clear space.** Keep an area as wide as two bars and their gap (5 of the mark's 16 grid units) free on every side.
The logo files are cropped to the artwork, so add this space yourself.

**Minimum size.** Below these sizes, switch to the icon.

| Version | Screen | Print |
|---|---|---|
| Horizontal | 16 px high | 5 mm high |
| Vertical | 48 px high | 14 mm high |
| Wordmark | 14 px high | 4 mm high |
| Icon | 16 px | 4 mm |

The mark sits on a 16 unit grid, so it is sharp at 16, 32, 48 and 64 px. At 24 px use `icons/mark-24.svg`, which is redrawn
for that grid.

**Do not**

- change the order, height or number of the bars, or move the cobalt bar;
- colour a bar green, amber or red to show a status;
- round the corners, add an outline, shadow or gradient, or tilt the mark;
- set the name in another typeface, or type it in Hanken Grotesk instead of using the file;
- put the `light` version on a dark background, or either colour version on a photograph;
- use the mark as a letter inside a word or sentence.

## Colour

The dashboard's `apps/dashboard/src/styles/tokens.css` is the source of truth. Contrast is measured against `--surface`
(white, or `#161a24` in the dark theme) and `--bg` (`#f6f7f9`, or `#0e1118`).

| Role | Token | Light | On surface / bg | Dark | On surface / bg |
|---|---|---|---|---|---|
| Ink | `--text` | `#131722` | 17.9 / 16.7 | `#e9ecf3` | 14.7 / 16.0 |
| Secondary text | `--text-2` | `#4a5265` | 7.8 / 7.3 | `#b0b8c9` | 8.7 / 9.5 |
| Tertiary text | `--text-3` | `#687084` | 5.0 / 4.6 | `#8a93a8` | 5.7 / 6.1 |
| Cobalt | `--accent` | `#2f4de0` | 6.4 / 6.0 | `#5b75ff` | 4.5 / 4.9 |
| Cobalt text | `--accent-text` | `#2a45cc` | 7.4 / 6.9 | `#9fb0ff` | 8.4 / 9.1 |

White on cobalt is 6.4 to 1. On the dark theme's lighter cobalt, use `#0b0e16` for text (5.0 to 1).

Status colours mean a status and nothing else. They never decorate, and they are never the only signal.

| Status | Token | Light | On surface / bg | Dark | On surface / bg |
|---|---|---|---|---|---|
| Operational | `--up` | `#1a8754` | 4.5 / 4.2 | `#3fb87f` | 6.9 / 7.5 |
| Degraded | `--degraded` | `#a5670f` | 4.6 / 4.3 | `#e0a63f` | 8.0 / 8.7 |
| Down | `--down` | `#c8372d` | 5.2 / 4.9 | `#f0746a` | 6.1 / 6.7 |
| Maintenance | `--maintenance` | `#5f7085` | 5.1 / 4.7 | `#9fb0c4` | 7.9 / 8.5 |
| Pending | `--pending` | `#8790a2` | 3.2 / 3.0 | `#7b859b` | 4.7 / 5.1 |

In the light theme, set small operational and degraded text on `--surface`: on `--bg` it falls below 4.5 to 1. Light pending
is for shapes only; write the word in `--text-2`.

## Typography

- **Hanken Grotesk** for everything people read. 400 for text, 560 for display lines, 650 for headings. Sentence case.
- **IBM Plex Mono** for code, addresses, tokens and measurements, not for atmosphere.

Both use the SIL Open Font License. The wordmark starts from Hanken Grotesk at weight 660. The V of the M and the tops of the
t and l were redrawn at 45 degrees to match the mark.

## Illustrations

- Build from bars 8 units wide with gaps of 4. Status graphics use 16 and 8.
- Say what the state means. *No incidents* is an unbroken history that lines up as a tick; *404* has an empty place where the
  middle digit belongs; *500* has a snapped bar.
- Ink is what exists. A dashed outline is an empty place. A pale bar is history. Cobalt is what comes next.
- Status graphics differ in shape as well as colour: full, lowered, broken, striped, empty.
- No people, no blobs, no perspective, no shadows.

Each illustration has three SVGs. The plain name (`no-monitors.svg`) uses the dashboard's CSS variables: inline it and it
follows the theme. `-light` and `-dark` have fixed colours for `<img>` and for tools that ignore CSS variables. An SVG in an
`<img>` cannot see the page's variables, so use the fixed versions there.

The SVGs have `role="img"` and a title. When visible text beside one says the same thing, hide it with `aria-hidden="true"`.

Diagrams, and the feature graphics with labels, use live text with a system fallback. Use the PNG where the exact typeface
matters.

## Files

All paths are under `assets/branding/`. Every SVG has a PNG next to it unless noted.

| Path | Contents |
|---|---|
| `logo/` | Four versions, each in `light`, `dark`, `mono-black` and `mono-white` |
| `icons/favicon.svg`, `favicon.ico` | Favicon. The SVG follows the browser theme; the ICO holds 16, 24, 32 and 48 px |
| `icons/mark-16.svg`, `mark-24.svg` | Pixel-fitted marks, exported as `favicon-16/24/32/48.png` |
| `icons/app-icon.svg` | Rounded app icon, exported at 1024, 512 and 192 px |
| `icons/app-icon-maskable.svg` | Full bleed, mark inside the central 80 % circle, exported at 512 and 192 px |
| `icons/apple-touch-icon.svg` | Full bleed, 180 px |
| `social/github-social-preview.png` | 1280 by 640. Upload it under the repository's Settings, Social preview |
| `readme/banner-light`, `banner-dark` | 1280 by 320 banner, PNG at twice that size |
| `website/hero-light`, `hero-dark` | 1584 by 720 hero graphic |
| `website/feature-*` | `checks`, `heartbeats`, `locations`, `status-pages`, `alerts`, `plugins`, each light and dark |
| `website/pattern-light`, `pattern-dark` | Seamless 96 by 128 tile |
| `illustrations/empty/` | `no-monitors`, `no-incidents`, `no-status-pages`, `no-agents`, `no-notifications`, `no-plugins`, `no-search-results` |
| `illustrations/status/` | `operational`, `degraded`, `down`, `maintenance`, `pending` |
| `illustrations/error/` | `404`, `500`, `offline`, `maintenance` |
| `docs/` | `architecture`, `heartbeat-flow`, `distributed-monitoring`, `plugin-sandbox`, each light and dark |
| `src/` | Source for all of the above |

For a banner that follows the reader's GitHub theme:

```html
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/branding/readme/banner-dark.svg">
  <img src="assets/branding/readme/banner-light.svg" alt="Monitorly: uptime, heartbeats and status pages on your own server">
</picture>
```

## Changing something

Edit the file in `src/`, then run `node scripts/export-brand.mjs`. It rewrites the SVGs and PNGs and copies the web icons to
`apps/dashboard/public`. Do not edit exported SVGs by hand; `node scripts/export-brand.mjs --check` reports any that differ
from their source. If Playwright has no browser installed, point `BRAND_CHROMIUM` at a Chromium or Chrome binary.

The taglines in the banner and social preview are outlines. To change their wording, edit and run `src/outline-text.py`.

## Name and logo

The Apache License 2.0 covers the code. Section 6 of that licence grants no rights to the Monitorly name, logo or other
marks of Domin Studio.

You may use them to refer to Monitorly truthfully, for example in an article, in a list of integrations or to say that your
service is monitored with it. Do not use them in the name or icon of your own product, or in a way that suggests that Domin
Studio made or endorses it. If you distribute a modified version, give it its own name and logo.
