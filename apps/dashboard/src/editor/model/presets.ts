import { DARK, LIGHT } from "./schema";
import type { FontStack, Palette } from "./types";

export interface PalettePreset {
  id: string;
  name: string;
  light: Palette;
  dark: Palette;
}

/** Status colours stay close to convention in every preset, so a page is readable at a glance. */
const lightStatus = { up: "#1a8754", degraded: "#a5670f", down: "#c8372d", maintenance: "#5f7085" };
const darkStatus = { up: "#3fb87f", degraded: "#e0a63f", down: "#ee6a5f", maintenance: "#9fb0c4" };

export const PALETTES: PalettePreset[] = [
  { id: "cobalt", name: "Cobalt", light: { ...LIGHT }, dark: { ...DARK } },
  {
    id: "graphite",
    name: "Graphite",
    light: {
      ...lightStatus,
      background: "#ffffff",
      surface: "#f5f5f6",
      text: "#161719",
      muted: "#5d6066",
      border: "#dcdde0",
      accent: "#26282c",
    },
    dark: {
      ...darkStatus,
      background: "#111214",
      surface: "#1b1c1f",
      text: "#ededef",
      muted: "#a0a3a9",
      border: "#303237",
      accent: "#e2e3e6",
    },
  },
  {
    id: "spruce",
    name: "Spruce",
    light: {
      ...lightStatus,
      background: "#f1f6f4",
      surface: "#ffffff",
      text: "#10231d",
      muted: "#4d655c",
      border: "#d2dfda",
      accent: "#0b6b55",
      up: "#23833f",
    },
    dark: {
      ...darkStatus,
      background: "#0b1714",
      surface: "#12221d",
      text: "#e3efea",
      muted: "#8fa9a0",
      border: "#22382f",
      accent: "#5fcbae",
      up: "#6fc06a",
    },
  },
  {
    id: "harbour",
    name: "Harbour",
    light: {
      ...lightStatus,
      background: "#eef4f8",
      surface: "#ffffff",
      text: "#0c2233",
      muted: "#4a6274",
      border: "#cddbe5",
      accent: "#0a6494",
    },
    dark: {
      ...darkStatus,
      background: "#081824",
      surface: "#0f2433",
      text: "#e2edf5",
      muted: "#8ea8ba",
      border: "#1e3a4e",
      accent: "#6cbfea",
    },
  },
  {
    id: "plum",
    name: "Plum",
    light: {
      ...lightStatus,
      background: "#f8f4f8",
      surface: "#ffffff",
      text: "#281a2c",
      muted: "#6a5870",
      border: "#e2d6e4",
      accent: "#83307f",
    },
    dark: {
      ...darkStatus,
      background: "#18101b",
      surface: "#231828",
      text: "#f1e8f3",
      muted: "#b09ab6",
      border: "#3b2a42",
      accent: "#e39adf",
    },
  },
  {
    id: "brick",
    name: "Brick",
    light: {
      ...lightStatus,
      background: "#ffffff",
      surface: "#f8f4f3",
      text: "#261815",
      muted: "#6d5a55",
      border: "#e6dad6",
      accent: "#a03a1e",
      down: "#b3261e",
    },
    dark: {
      ...darkStatus,
      background: "#1a1210",
      surface: "#261b18",
      text: "#f4eae7",
      muted: "#b79f98",
      border: "#402e29",
      accent: "#f2a182",
    },
  },
  {
    id: "signal",
    name: "Signal",
    light: {
      ...lightStatus,
      background: "#fffbea",
      surface: "#ffffff",
      text: "#1d1a0b",
      muted: "#625c40",
      border: "#e6dfbf",
      accent: "#6c5600",
    },
    dark: {
      ...darkStatus,
      background: "#14130c",
      surface: "#201e14",
      text: "#f3f0df",
      muted: "#aaa589",
      border: "#37341f",
      accent: "#f2cf3a",
      degraded: "#ef9d4a",
    },
  },
  {
    id: "contrast",
    name: "High contrast",
    light: {
      background: "#ffffff",
      surface: "#ffffff",
      text: "#000000",
      muted: "#383838",
      border: "#6b6b6b",
      accent: "#0032a0",
      up: "#006b3a",
      degraded: "#8a4b00",
      down: "#b00012",
      maintenance: "#3f4f63",
    },
    dark: {
      background: "#000000",
      surface: "#0c0c0c",
      text: "#ffffff",
      muted: "#d0d0d0",
      border: "#8c8c8c",
      accent: "#a9c4ff",
      up: "#5ee29b",
      degraded: "#ffc24a",
      down: "#ff8f86",
      maintenance: "#c3d2e6",
    },
  },
];

export const matchPreset = (light: Palette, dark: Palette): PalettePreset | null =>
  PALETTES.find(
    (p) =>
      (Object.keys(light) as (keyof Palette)[]).every((k) => p.light[k] === light[k]) &&
      (Object.keys(dark) as (keyof Palette)[]).every((k) => p.dark[k] === dark[k]),
  ) ?? null;

/** Stacks for previewing a choice inside the dashboard; the renderer owns the published ones. */
export const FONTS: { id: FontStack; name: string; stack: string }[] = [
  { id: "system", name: "System", stack: "system-ui, sans-serif" },
  {
    id: "humanist",
    name: "Humanist",
    stack: 'Seravek, "Gill Sans Nova", Ubuntu, Calibri, "DejaVu Sans", source-sans-pro, sans-serif',
  },
  {
    id: "geometric",
    name: "Geometric",
    stack: 'Avenir, Montserrat, Corbel, "URW Gothic", source-sans-pro, sans-serif',
  },
  {
    id: "rounded",
    name: "Rounded",
    stack:
      'ui-rounded, "Hiragino Maru Gothic ProN", Quicksand, Comfortaa, Manjari, "Arial Rounded MT Bold", Calibri, sans-serif',
  },
  {
    id: "serif",
    name: "Serif",
    stack: 'Charter, "Bitstream Charter", "Sitka Text", Cambria, Georgia, serif',
  },
  {
    id: "mono",
    name: "Monospace",
    stack: 'ui-monospace, "Cascadia Code", "Source Code Pro", Menlo, Consolas, monospace',
  },
];

export const PALETTE_LABELS: Record<keyof Palette, string> = {
  background: "Page background",
  surface: "Cards",
  text: "Text",
  muted: "Muted text",
  border: "Borders",
  accent: "Accent and links",
  up: "Operational",
  degraded: "Degraded",
  down: "Down",
  maintenance: "Maintenance",
};
