import type { Palette, Theme } from "./types";

/** Colour parsing and WCAG 2.2 contrast for `#rrggbb` and `#rrggbbaa`. */

export type Rgba = [r: number, g: number, b: number, a: number];

export const isColor = (value: string): boolean => /^#([0-9a-f]{6}|[0-9a-f]{8})$/i.test(value);

export function parseColor(value: string): Rgba | null {
  if (!isColor(value)) return null;
  const at = (i: number) => parseInt(value.slice(i, i + 2), 16);
  return [at(1), at(3), at(5), value.length === 9 ? at(7) / 255 : 1];
}

/** `top` laid over an opaque `under`. */
export const over = (top: Rgba, under: Rgba): Rgba => [
  top[0] * top[3] + under[0] * (1 - top[3]),
  top[1] * top[3] + under[1] * (1 - top[3]),
  top[2] * top[3] + under[2] * (1 - top[3]),
  1,
];

function luminance([r, g, b]: Rgba): number {
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

/** Contrast of `text` on `ground`, 1 to 21. Null when either colour is invalid. */
export function contrast(text: string, ground: string, base = "#ffffff"): number | null {
  const t = parseColor(text);
  const g = parseColor(ground);
  const b = parseColor(base);
  if (!t || !g || !b) return null;
  const back = over(g, b);
  const [x, y] = [luminance(over(t, back)), luminance(back)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

export interface ContrastIssue {
  /** Palette entry to change. */
  key: keyof Palette;
  message: string;
  ratio: number;
  needed: number;
}

const CHECKS: [key: keyof Palette, on: keyof Palette, needed: number, what: string][] = [
  ["text", "background", 4.5, "Text on the page background"],
  ["text", "surface", 4.5, "Text on cards"],
  ["muted", "background", 4.5, "Muted text on the page background"],
  ["muted", "surface", 4.5, "Muted text on cards"],
  ["accent", "background", 4.5, "Links on the page background"],
  ["accent", "surface", 4.5, "Links on cards"],
  ["up", "surface", 3, "Operational colour on cards"],
  ["degraded", "surface", 3, "Degraded colour on cards"],
  ["down", "surface", 3, "Down colour on cards"],
  ["maintenance", "surface", 3, "Maintenance colour on cards"],
];

/** Palette pairs below WCAG AA: 4.5:1 for text, 3:1 for status marks. Worst ground per colour. */
export function contrastIssues(palette: Palette): ContrastIssue[] {
  const worst = new Map<keyof Palette, ContrastIssue>();
  for (const [key, on, needed, what] of CHECKS) {
    const ratio = contrast(palette[key], palette[on], palette.background);
    if (ratio === null || ratio >= needed) continue;
    const known = worst.get(key);
    if (known && known.ratio <= ratio) continue;
    // Rounded down, so 4.49 never reads as a passing 4.5.
    const shown = (Math.floor(ratio * 10) / 10).toFixed(1);
    worst.set(key, {
      key,
      ratio,
      needed,
      message: `${what} has a contrast of ${shown}:1. Aim for ${needed}:1 or more.`,
    });
  }
  return [...worst.values()];
}

/** Palettes a visitor can actually see with the theme's mode. */
export const visiblePalettes = (theme: Theme): ("colors" | "colors_dark")[] =>
  theme.mode === "light" ? ["colors"] : theme.mode === "dark" ? ["colors_dark"] : ["colors", "colors_dark"];
