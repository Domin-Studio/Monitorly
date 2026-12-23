import { contrast, over, parseColor, type Rgba } from "../editor/model/color";
import { FONTS, PALETTES } from "../editor/model/presets";
import { defaultTheme } from "../editor/model/schema";
import type { Palette, Theme } from "../editor/model/types";

/** Turns the ten colours of a theme into the design tokens of the dashboard (`styles/tokens.css`). */

const WHITE = "#ffffff";
const INK = "#0b0e16";
const TEXT = 4.55;
const GRAPHIC = 3.05;

const hex = (c: Rgba) =>
  `#${c
    .slice(0, 3)
    .map((v) => Math.round(v).toString(16).padStart(2, "0"))
    .join("")}`;
const rgba = (c: string): Rgba => parseColor(c) ?? [0, 0, 0, 1];
/** `amount` of `b` blended into `a`. */
export function mix(a: string, b: string, amount: number): string {
  const [r, g, bl] = rgba(b);
  return hex(over([r, g, bl, amount], rgba(a)));
}
const flat = (top: string, under: string) => hex(over(rgba(top), rgba(under)));
const worst = (c: string, grounds: string[]) => Math.min(...grounds.map((g) => contrast(c, g) ?? 1));

/** The colour, or the nearest tint or shade of it that is readable on every ground. */
export function ensure(color: string, grounds: string[], needed: number): string {
  if (worst(color, grounds) >= needed) return color;
  const pole = worst("#000000", grounds) > worst(WHITE, grounds) ? "#000000" : WHITE;
  for (let i = 1; i <= 20; i++) {
    const next = mix(color, pole, i / 20);
    if (worst(next, grounds) >= needed) return next;
  }
  return pole;
}

export type Tokens = Record<`--${string}`, string>;

function paletteTokens(p: Palette, dark: boolean): Tokens {
  const bg = flat(p.background, dark ? "#000000" : WHITE);
  const surface = flat(p.surface, bg);
  const text = ensure(flat(p.text, bg), [bg, surface], 7);
  const surface2 = mix(surface, text, 0.06);
  const hover = mix(surface, text, 0.09);
  const grounds = [bg, surface, surface2, hover];
  const muted = flat(p.muted, bg);
  const border = flat(p.border, surface);
  const accent = ensure(flat(p.accent, surface), [bg, surface], GRAPHIC);
  const onAccent = (contrast(WHITE, accent) ?? 0) >= TEXT ? WHITE : INK;
  // White and ink cannot both fail, but a middle tone may need a push for small text.
  const fill = ensure(accent, [onAccent], TEXT);
  const soft = (c: string) => mix(surface, c, dark ? 0.2 : 0.12);
  // Around a middle grey, a tinted ground leaves no readable text. Then there is no tint.
  const tint = soft(fill);
  const accentText = ensure(fill, [...grounds, tint], TEXT);
  const accentSoft = worst(accentText, [tint]) >= TEXT ? tint : surface2;
  const tokens: Tokens = {
    "--bg": bg,
    "--surface": surface,
    "--surface-2": surface2,
    "--surface-hover": hover,
    "--text": text,
    "--text-2": ensure(mix(muted, text, 0.25), grounds, TEXT),
    "--text-3": ensure(muted, grounds, TEXT),
    "--border": border,
    "--border-strong": mix(border, text, 0.28),
    "--accent": fill,
    // Away from the label, so that hovering never lowers its contrast.
    "--accent-hover": mix(fill, onAccent === WHITE ? "#000000" : WHITE, 0.14),
    "--accent-text": accentText,
    "--accent-soft": accentSoft,
    "--on-accent": onAccent,
    "--pending": ensure(muted, [surface], GRAPHIC),
    "--series-1": accent,
  };
  for (const name of ["up", "degraded", "down", "maintenance"] as const) {
    const base = flat(p[name], surface);
    const ground = soft(base);
    // Marks are also used as text on cards, hence the stricter limit.
    const mark = ensure(base, [bg, surface], TEXT);
    tokens[`--${name}`] = mark;
    tokens[`--${name}-soft`] = ground;
    if (name !== "maintenance") tokens[`--${name}-text`] = ensure(mark, [ground, surface], TEXT);
  }
  return tokens;
}

export interface Look {
  light: Tokens;
  dark: Tokens;
}

/** Corners above this size do not fit the small controls of the dashboard. */
const MAX_RADIUS = 14;

export function look(theme: Theme): Look {
  const r = Math.min(theme.radius, MAX_RADIUS);
  const shared: Tokens = {
    "--radius-sm": `${Math.round(r * 0.6)}px`,
    "--radius": `${r}px`,
    "--radius-lg": `${Math.round(r * 1.5)}px`,
  };
  // The system font of a status page saves visitors a download; the dashboard keeps its own.
  const body = theme.font_body !== "system" && FONTS.find((f) => f.id === theme.font_body)?.stack;
  const heading = theme.font_heading !== "system" && FONTS.find((f) => f.id === theme.font_heading)?.stack;
  if (body) shared["--font"] = body;
  if (heading) shared["--font-heading"] = heading;
  return {
    light: { ...paletteTokens(theme.colors, false), ...shared },
    dark: { ...paletteTokens(theme.colors_dark, true), ...shared },
  };
}

/** Palettes that ship with Monitorly, next to the default look. */
export const PRESETS = PALETTES.filter((p) => p.id !== "cobalt").map((p) => ({
  choice: `preset:${p.id}`,
  name: p.name,
  theme: { ...defaultTheme(), radius: 6, colors: p.light, colors_dark: p.dark } satisfies Theme,
}));

/** Reads an exported theme. Throws an error with a message for people. */
export function parseThemeFile(text: string): { name: string; theme: Partial<Theme> } {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    throw new Error("This file is not valid JSON.");
  }
  const file = data as { name?: unknown; theme?: unknown };
  if (!file || typeof file !== "object" || !file.theme || typeof file.theme !== "object")
    throw new Error("This file does not contain a Monitorly theme.");
  return {
    name:
      typeof file.name === "string" && file.name.trim() ? file.name.trim().slice(0, 80) : "Imported theme",
    theme: file.theme as Partial<Theme>,
  };
}
export const themeFile = (name: string, theme: Theme) =>
  JSON.stringify({ format: "monitorly-theme", version: 1, name, theme }, null, 2);
