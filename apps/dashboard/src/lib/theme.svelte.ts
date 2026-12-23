import { all } from "./api";
import { look, PRESETS, type Look, type Tokens } from "./colours";
import { live } from "./live";
import type { SavedTheme } from "./types";

export type ThemeChoice = "light" | "dark" | "system";
const KEY = "monitorly.theme";
/** What this browser chose: empty for the default of the organisation. */
const COLOURS_KEY = "monitorly.colours";
/** The resulting tokens, for `public/theme.js`. */
const LOOK_KEY = "monitorly.look";
/** Overrides an organisation default with the colours that ship with Monitorly. */
export const BUILT_IN = "monitorly";
const media = matchMedia("(prefers-color-scheme: dark)");

function stored(): ThemeChoice {
  const value = localStorage.getItem(KEY);
  return value === "light" || value === "dark" ? value : "system";
}
function storedLook(): Look | null {
  try {
    return JSON.parse(localStorage.getItem(LOOK_KEY) ?? "null");
  } catch {
    return null;
  }
}

class Theme {
  choice = $state<ThemeChoice>(stored());
  colours = $state(localStorage.getItem(COLOURS_KEY) ?? "");
  /** Themes of the current organisation. */
  saved = $state.raw<SavedTheme[]>([]);
  #default = "";
  #base: string | null = null;
  #look = storedLook();
  #set: string[] = [];
  #systemDark = $state(media.matches);
  readonly dark = $derived(this.choice === "dark" || (this.choice === "system" && this.#systemDark));

  constructor() {
    media.addEventListener("change", (event) => {
      this.#systemDark = event.matches;
      this.#apply();
    });
    addEventListener("storage", (event) => {
      if (event.key === KEY) this.choice = stored();
      else if (event.key === COLOURS_KEY) this.colours = event.newValue ?? "";
      else return;
      this.#resolve();
    });
    live.onMessage((message) => {
      if (message.type === "changed" && message.collection === "themes") void this.reload();
    });
  }
  set(choice: ThemeChoice) {
    this.choice = choice;
    if (choice === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, choice);
    this.#apply();
  }
  setColours(choice: string) {
    this.colours = choice;
    if (choice) localStorage.setItem(COLOURS_KEY, choice);
    else localStorage.removeItem(COLOURS_KEY);
    this.#resolve();
  }
  /** Follows the current organisation. `base` is null when nobody is signed in. */
  async follow(base: string | null, preset: string) {
    this.#default = preset;
    if (base !== this.#base) {
      this.#base = base;
      this.saved = [];
      if (base) return this.reload();
    }
    if (base) this.#resolve();
  }
  async reload() {
    const base = this.#base;
    if (!base) return;
    try {
      const list = await all<SavedTheme>(`${base}/themes`);
      if (base !== this.#base) return;
      this.saved = list;
      this.#resolve();
    } catch {
      // The last known look stays.
    }
  }
  #resolve() {
    const find = (choice: string) =>
      PRESETS.find((p) => p.choice === choice)?.theme ?? this.saved.find((t) => t.id === choice)?.theme;
    // A theme of another organisation, or a deleted one, falls back to the default.
    const theme = this.colours === BUILT_IN ? undefined : (find(this.colours) ?? find(this.#default));
    this.#look = theme ? look(theme) : null;
    if (this.#look) localStorage.setItem(LOOK_KEY, JSON.stringify(this.#look));
    else localStorage.removeItem(LOOK_KEY);
    this.#apply();
  }
  #apply() {
    const root = document.documentElement;
    root.dataset.theme = this.dark ? "dark" : "light";
    const tokens: Tokens = this.#look?.[this.dark ? "dark" : "light"] ?? {};
    // The first pass also takes back what `theme.js` has set.
    for (const name of [...this.#set, ...Array.from(root.style)])
      if (name.startsWith("--") && !(name in tokens)) root.style.removeProperty(name);
    for (const [name, value] of Object.entries(tokens)) root.style.setProperty(name, value);
    this.#set = Object.keys(tokens);
  }
}

export const theme = new Theme();
