import { untrack } from "svelte";
import { live } from "./live";
import type { LiveMessage } from "./types";

export interface ResourceOptions {
  /** Refetch when a `changed` message names one of these collections. */
  collections?: readonly string[];
  /** Refetch after other live messages. */
  when?: (message: LiveMessage) => boolean;
  every?: number;
}

/**
 * Loads data for the current component. The loader runs again when reactive values it reads change; the
 * previous data stays visible meanwhile, and answers that arrive out of order are dropped.
 */
export class Resource<T> {
  data = $state.raw<T>();
  error = $state.raw<Error>();
  loading = $state(true);
  #controller?: AbortController;
  #timer?: ReturnType<typeof setTimeout>;

  constructor(
    private readonly loader: (signal: AbortSignal) => Promise<T>,
    options: ResourceOptions = {},
  ) {
    $effect(() => {
      void this.#run();
      return () => this.#controller?.abort();
    });
    $effect(() => {
      const stop = [live.onReconnect(() => this.refetchSoon())];
      if (options.collections || options.when) {
        stop.push(
          live.onMessage((message) => {
            const hit =
              (message.type === "changed" && options.collections?.includes(message.collection)) ||
              options.when?.(message);
            if (hit) this.refetchSoon();
          }),
        );
      }
      const poll = options.every ? setInterval(() => void this.refetch(), options.every) : undefined;
      return () => {
        for (const off of stop) off();
        clearInterval(poll);
        clearTimeout(this.#timer);
      };
    });
  }

  async #run() {
    this.#controller?.abort();
    const controller = (this.#controller = new AbortController());
    untrack(() => (this.loading = true));
    try {
      const data = await this.loader(controller.signal);
      if (controller.signal.aborted) return;
      this.data = data;
      this.error = undefined;
    } catch (error) {
      if (controller.signal.aborted) return;
      this.error = error as Error;
    }
    this.loading = false;
  }

  refetch(): Promise<void> {
    return untrack(() => this.#run());
  }
  /** Coalesces bursts of live messages into one request. */
  refetchSoon() {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.refetch(), 250);
  }
}
