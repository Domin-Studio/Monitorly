import { describe, expect, it } from "vitest";
import { contrast } from "../editor/model/color";
import { defaultTheme } from "../editor/model/schema";
import { look, parseThemeFile, PRESETS, themeFile } from "./colours";

const pairs: [text: `--${string}`, ground: `--${string}`][] = [
  ["--text", "--bg"],
  ["--text-2", "--surface-hover"],
  ["--text-3", "--bg"],
  ["--text-3", "--surface-2"],
  ["--accent-text", "--accent-soft"],
  ["--on-accent", "--accent"],
  ["--on-accent", "--accent-hover"],
  ["--up-text", "--up-soft"],
  ["--degraded-text", "--degraded-soft"],
  ["--down-text", "--down-soft"],
  ["--down", "--surface"],
];

describe("look", () => {
  it("is readable for every preset and for careless choices", () => {
    const grey = Object.fromEntries(Object.keys(defaultTheme().colors).map((k) => [k, "#808080"]));
    const neon = { ...defaultTheme().colors, background: "#ffff00", surface: "#00ffcc", accent: "#ffff66" };
    const careless = [grey, neon].map((c) => ({
      ...defaultTheme(),
      colors: c as never,
      colors_dark: c as never,
    }));
    for (const theme of [...PRESETS.map((p) => p.theme), defaultTheme(), ...careless]) {
      for (const tokens of Object.values(look(theme))) {
        // A middle grey cannot carry stricter text than about 5:1.
        for (const [text, ground] of pairs)
          expect(contrast(tokens[text], tokens[ground]), `${text} on ${ground}`).toBeGreaterThanOrEqual(4.4);
      }
    }
  });
  it("keeps corners and fonts within what the dashboard can show", () => {
    const { light } = look({ ...defaultTheme(), radius: 24, font_body: "serif" });
    expect(light["--radius"]).toBe("14px");
    expect(light["--font"]).toMatch(/serif/);
    expect(light["--font-heading"]).toBeUndefined();
  });
});

describe("theme files", () => {
  it("can be read back", () => {
    const theme = defaultTheme();
    expect(parseThemeFile(themeFile("Night", theme))).toEqual({ name: "Night", theme });
  });
  it("explains what is wrong", () => {
    expect(() => parseThemeFile("{")).toThrow("not valid JSON");
    expect(() => parseThemeFile("[]")).toThrow("does not contain");
    expect(() => parseThemeFile("null")).toThrow("does not contain");
  });
});
