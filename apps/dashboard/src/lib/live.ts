import type { LiveMessage } from "./types";

type Listener = (message: LiveMessage) => void;

/** Receive-only WebSocket that reconnects with backoff and tells pages when to refetch. */
export class LiveConnection {
  #socket?: WebSocket;
  #org?: string;
  #attempt = 0;
  #timer?: ReturnType<typeof setTimeout>;
  #stable?: ReturnType<typeof setTimeout>;
  #wasOpen = false;
  #listeners = new Set<Listener>();
  #reconnected = new Set<() => void>();
  #state = new Set<(connected: boolean) => void>();

  constructor(
    private readonly create: (url: string) => WebSocket = (url) => new WebSocket(url),
    private readonly random: () => number = Math.random,
  ) {}

  connect(org: string) {
    if (this.#org === org) return;
    this.disconnect();
    this.#org = org;
    this.#open();
  }

  disconnect() {
    clearTimeout(this.#timer);
    clearTimeout(this.#stable);
    this.#org = undefined;
    this.#attempt = 0;
    this.#wasOpen = false;
    const socket = this.#socket;
    this.#socket = undefined;
    socket?.close();
  }

  /** Retries at once, e.g. when the browser comes back online. */
  wake() {
    if (!this.#org || this.#socket) return;
    clearTimeout(this.#timer);
    this.#attempt = 0;
    this.#open();
  }

  onMessage(listener: Listener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }
  /** Messages sent while disconnected are lost, so visible data has to be fetched again. */
  onReconnect(listener: () => void): () => void {
    this.#reconnected.add(listener);
    return () => this.#reconnected.delete(listener);
  }
  onState(listener: (connected: boolean) => void): () => void {
    this.#state.add(listener);
    return () => this.#state.delete(listener);
  }

  #open() {
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    const socket = this.create(
      `${scheme}//${location.host}/api/v1/live?org=${encodeURIComponent(this.#org ?? "")}`,
    );
    this.#socket = socket;
    socket.onopen = () => {
      if (this.#socket !== socket) return;
      for (const listener of this.#state) listener(true);
      if (this.#wasOpen) for (const listener of this.#reconnected) listener();
      this.#wasOpen = true;
      // A server that accepts and drops the connection must not reset the backoff.
      this.#stable = setTimeout(() => (this.#attempt = 0), 5000);
    };
    socket.onmessage = (event) => {
      if (this.#socket !== socket) return;
      let message: LiveMessage;
      try {
        message = JSON.parse(String(event.data)) as LiveMessage;
      } catch {
        return;
      }
      for (const listener of this.#listeners) listener(message);
    };
    socket.onclose = () => {
      if (this.#socket !== socket) return;
      this.#socket = undefined;
      clearTimeout(this.#stable);
      for (const listener of this.#state) listener(false);
      const delay = Math.min(30_000, 1000 * 2 ** this.#attempt++) * (0.7 + this.random() * 0.6);
      this.#timer = setTimeout(() => this.#open(), delay);
    };
  }
}

export const live = new LiveConnection();
