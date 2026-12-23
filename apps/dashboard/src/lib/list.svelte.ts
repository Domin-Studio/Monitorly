import { untrack } from "svelte";
import { api, type Query } from "./api";
import { live } from "./live";
import type { Page } from "./types";

/** Cursor-paged list with "load more". Resets when the path or query changes. */
export class PagedList<T> {
  items = $state.raw<T[]>([]);
  cursor = $state<string | null>(null);
  loading = $state(true);
  loaded = $state(false);
  error = $state.raw<Error>();
  #controller?: AbortController;

  constructor(
    /** Undefined while there is nothing to ask for, such as the history of an unsaved object. */
    private readonly source: () => { path: string; query?: Query } | undefined,
    options: { limit?: number; collections?: readonly string[] } = {},
  ) {
    this.#limit = options.limit ?? 50;
    $effect(() => {
      this.source();
      untrack(() => void this.refetch());
      return () => this.#controller?.abort();
    });
    $effect(() => {
      const stop = [live.onReconnect(() => void this.refetch())];
      if (options.collections) {
        stop.push(
          live.onMessage((m) => {
            if (m.type === "changed" && options.collections?.includes(m.collection)) void this.refetch();
          }),
        );
      }
      return () => stop.forEach((off) => off());
    });
  }
  readonly #limit: number;

  async #fetch(cursor: string | null, limit: number): Promise<Page<T> | undefined> {
    this.#controller?.abort();
    const source = this.source();
    if (!source) return;
    const controller = (this.#controller = new AbortController());
    this.loading = true;
    try {
      const { path, query } = source;
      const page = await api.get<Page<T>>(path, { limit, ...query, cursor }, { signal: controller.signal });
      if (controller.signal.aborted) return;
      this.error = undefined;
      this.loading = false;
      this.loaded = true;
      return page;
    } catch (error) {
      if (controller.signal.aborted) return;
      this.error = error as Error;
      this.loading = false;
    }
  }

  /** Reloads as many rows as are on screen so that a live update does not collapse the list. */
  async refetch() {
    const page = await this.#fetch(null, Math.min(200, Math.max(this.#limit, this.items.length)));
    if (page) {
      this.items = page.data;
      this.cursor = page.next_cursor;
    }
  }
  async more() {
    if (!this.cursor || this.loading) return;
    const page = await this.#fetch(this.cursor, this.#limit);
    if (page) {
      this.items = [...this.items, ...page.data];
      this.cursor = page.next_cursor;
    }
  }
}
