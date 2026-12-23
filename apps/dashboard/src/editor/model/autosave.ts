export type SaveState = "saved" | "pending" | "saving" | "offline" | "conflict" | "error";

/** Thrown by the save function to tell the scheduler what kind of failure occurred. */
export class SaveError extends Error {
  readonly reason: "offline" | "conflict" | "rejected";
  constructor(reason: "offline" | "conflict" | "rejected", message: string) {
    super(message);
    this.reason = reason;
  }
}

interface Options<T> {
  save: (value: T) => Promise<void>;
  onState: (state: SaveState, message: string) => void;
  delay?: number;
  /** Upper bound on unsaved time during continuous editing. */
  maxWait?: number;
  retry?: number[];
}

/**
 * Debounced, single-flight saving. Edits made during a request are saved right after it, a lost
 * connection is retried with growing delays, and a conflict stops saving until `resolve`.
 */
export class Autosave<T extends object> {
  #o: Required<Options<T>>;
  #pending: T | null = null;
  #since = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #running: Promise<void> | null = null;
  #failures = 0;
  #state: SaveState = "saved";

  constructor(options: Options<T>) {
    this.#o = { delay: 1000, maxWait: 6000, retry: [2000, 5000, 15000, 30000], ...options };
  }

  get state(): SaveState {
    return this.#state;
  }

  get clean(): boolean {
    return this.#pending === null && this.#running === null;
  }

  /** Records the latest value and schedules a save. */
  change(value: T): void {
    const now = Date.now();
    if (this.#pending === null) this.#since = now;
    this.#pending = value;
    if (this.#state === "conflict") return;
    if (!this.#running && this.#state !== "offline") this.#set("pending");
    if (this.#state === "offline") return;
    const wait = Math.min(this.#o.delay, Math.max(0, this.#since + this.#o.maxWait - now));
    this.#schedule(wait);
  }

  /** Saves now and resolves when nothing is pending. False when the value could not be saved. */
  async flush(): Promise<boolean> {
    clearTimeout(this.#timer);
    if (this.#state === "conflict") return false;
    if (this.#running) {
      await this.#running;
      if (this.#stuck()) return false;
    }
    while (this.#pending !== null) {
      clearTimeout(this.#timer);
      await this.#run();
      if (this.#stuck()) return false;
    }
    return true;
  }

  /** Leaves the conflict state: with a value it is saved over the other version, without it local edits are dropped. */
  async resolve(value: T | null): Promise<boolean> {
    this.#pending = value;
    this.#failures = 0;
    this.#set(value ? "pending" : "saved");
    return value ? this.flush() : true;
  }

  /** Call when the browser reports a connection again. */
  online(): void {
    if (this.#state === "offline") this.#schedule(0);
  }

  stop(): void {
    clearTimeout(this.#timer);
  }

  #stuck(): boolean {
    return this.#state === "offline" || this.#state === "conflict" || this.#state === "error";
  }

  #set(state: SaveState, message = ""): void {
    this.#state = state;
    this.#o.onState(state, message);
  }

  #schedule(ms: number): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#run(), ms);
  }

  #run(): Promise<void> {
    if (this.#running) return this.#running;
    const value = this.#pending;
    if (value === null) return Promise.resolve();
    this.#pending = null;
    this.#set("saving");
    this.#running = this.#attempt(value).finally(() => {
      this.#running = null;
    });
    return this.#running;
  }

  async #attempt(value: T): Promise<void> {
    try {
      await this.#o.save(value);
      this.#failures = 0;
      this.#since = Date.now();
      this.#set(this.#pending === null ? "saved" : "pending");
      if (this.#pending !== null) this.#schedule(this.#o.delay);
    } catch (error) {
      this.#pending ??= value;
      const reason = error instanceof SaveError ? error.reason : "rejected";
      const message = error instanceof Error ? error.message : String(error);
      if (reason === "conflict") this.#set("conflict", message);
      else if (reason === "offline") {
        this.#set("offline", message);
        const delays = this.#o.retry;
        this.#schedule(delays[Math.min(this.#failures++, delays.length - 1)]!);
      } else this.#set("error", message);
    }
  }
}
