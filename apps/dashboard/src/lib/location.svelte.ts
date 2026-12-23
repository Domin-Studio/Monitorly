type Guard = () => boolean | Promise<boolean>;

class Location {
  pathname = $state(location.pathname);
  search = $state(location.search);
  hash = $state(location.hash);
  readonly query = $derived(new URLSearchParams(this.search));
  #guards = new Set<Guard>();
  #index = (history.state?.index as number | undefined) ?? 0;
  #restoring = false;

  constructor() {
    history.replaceState({ ...history.state, index: this.#index }, "");
    addEventListener("popstate", async (event) => {
      const index = (event.state?.index as number | undefined) ?? 0;
      if (this.#restoring) {
        this.#restoring = false;
        return;
      }
      if (location.pathname !== this.pathname && this.#guards.size) {
        // Undo the browser's move first: a guard may take a while to answer.
        const delta = index - this.#index;
        if (delta) {
          this.#restoring = true;
          history.go(-delta);
          if (await this.#allowed()) {
            this.#guards.clear();
            history.go(delta);
          }
          return;
        }
      }
      this.#index = index;
      this.#sync();
    });
  }

  #sync() {
    this.pathname = location.pathname;
    this.search = location.search;
    this.hash = location.hash;
  }
  async #allowed() {
    for (const guard of this.#guards) if (!(await guard())) return false;
    return true;
  }

  /** Registers a check that runs before leaving the page; returns the function that removes it. */
  guard(check: Guard): () => void {
    this.#guards.add(check);
    return () => this.#guards.delete(check);
  }

  async go(url: string, options: { replace?: boolean; keepScroll?: boolean; force?: boolean } = {}) {
    const target = new URL(url, location.origin);
    const samePage = target.pathname === location.pathname;
    if (!samePage && !options.force && !(await this.#allowed())) return;
    if (options.replace) history.replaceState({ index: this.#index }, "", target);
    else history.pushState({ index: ++this.#index }, "", target);
    this.#sync();
    if (!samePage && !options.keepScroll) scrollTo(0, 0);
  }

  /** Changes query parameters in place; empty values are removed. */
  setQuery(values: Record<string, string | null | undefined>) {
    const query = new URLSearchParams(location.search);
    for (const [key, value] of Object.entries(values)) {
      if (value) query.set(key, value);
      else query.delete(key);
    }
    const text = query.toString();
    void this.go(location.pathname + (text ? `?${text}` : "") + location.hash, { replace: true });
  }
}

export const route = new Location();
export const go = route.go.bind(route);
