interface Options<T> {
  render: (value: T, signal: AbortSignal) => Promise<string>;
  onHtml: (html: string, value: T) => void;
  onError: (error: unknown) => void;
  interval?: number;
}

/**
 * Server renders for the canvas. The first change renders at once, further changes at most every
 * `interval`. A newer request supersedes the one in flight, so an old response is never shown.
 */
export class RenderQueue<T> {
  #o: Required<Options<T>>;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #next: { value: T } | null = null;
  #last = -Infinity;
  /** Duration of the last render; a slow server gets fewer requests, so some finish. */
  #took = 0;
  #abort: AbortController | null = null;

  constructor(options: Options<T>) {
    this.#o = { interval: 150, ...options };
  }

  request(value: T): void {
    this.#next = { value };
    clearTimeout(this.#timer);
    const wait = this.#last + Math.max(this.#o.interval, this.#took * 1.25) - performance.now();
    if (wait <= 0) this.#run();
    else this.#timer = setTimeout(() => this.#run(), wait);
  }

  stop(): void {
    clearTimeout(this.#timer);
    this.#next = null;
    this.#abort?.abort();
    this.#abort = null;
  }

  async #run(): Promise<void> {
    if (!this.#next) return;
    const { value } = this.#next;
    this.#next = null;
    this.#last = performance.now();
    this.#abort?.abort();
    const abort = (this.#abort = new AbortController());
    try {
      const html = await this.#o.render(value, abort.signal);
      if (this.#abort !== abort) return;
      this.#took = performance.now() - this.#last;
      this.#o.onHtml(html, value);
    } catch (error) {
      if (this.#abort === abort) this.#o.onError(error);
    }
  }
}
