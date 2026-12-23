export type ThemeChoice = "light" | "dark" | "system";
const KEY = "monitorly.theme";
const media = matchMedia("(prefers-color-scheme: dark)");

function stored(): ThemeChoice {
  const value = localStorage.getItem(KEY);
  return value === "light" || value === "dark" ? value : "system";
}

class Theme {
  choice = $state<ThemeChoice>(stored());
  #systemDark = $state(media.matches);
  readonly dark = $derived(this.choice === "dark" || (this.choice === "system" && this.#systemDark));

  constructor() {
    media.addEventListener("change", (event) => {
      this.#systemDark = event.matches;
      this.#apply();
    });
    addEventListener("storage", (event) => {
      if (event.key !== KEY) return;
      this.choice = stored();
      this.#apply();
    });
  }
  set(choice: ThemeChoice) {
    this.choice = choice;
    if (choice === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, choice);
    this.#apply();
  }
  #apply() {
    document.documentElement.dataset.theme = this.dark ? "dark" : "light";
  }
}

export const theme = new Theme();
