import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { LiveConnection } from "./live";

class FakeSocket {
  static all: FakeSocket[] = [];
  onopen?: () => void;
  onmessage?: (event: { data: string }) => void;
  onclose?: () => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  close() {
    this.onclose?.();
  }
}
const last = () => FakeSocket.all.at(-1) as FakeSocket;
const connect = () => {
  const live = new LiveConnection(
    (url) => new FakeSocket(url) as unknown as WebSocket,
    () => 0.5,
  );
  live.connect("org_1");
  return live;
};

beforeEach(() => {
  FakeSocket.all = [];
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

it("delivers messages and ignores broken ones", () => {
  const live = connect();
  const seen = vi.fn();
  live.onMessage(seen);
  last().onmessage?.({ data: "{" });
  last().onmessage?.({ data: '{"type":"changed","collection":"monitors","id":"m"}' });
  expect(last().url).toContain("/api/v1/live?org=org_1");
  expect(seen).toHaveBeenCalledExactlyOnceWith({ type: "changed", collection: "monitors", id: "m" });
});

it("waits longer after each failure and reports the reconnection", () => {
  const live = connect();
  const reconnected = vi.fn();
  live.onReconnect(reconnected);
  last().onopen?.();
  last().onclose?.();
  vi.advanceTimersByTime(1000);
  expect(FakeSocket.all).toHaveLength(2);
  last().onclose?.();
  vi.advanceTimersByTime(1999);
  expect(FakeSocket.all).toHaveLength(2);
  vi.advanceTimersByTime(1);
  expect(FakeSocket.all).toHaveLength(3);
  expect(reconnected).not.toHaveBeenCalled();
  last().onopen?.();
  expect(reconnected).toHaveBeenCalledOnce();
});

it("stays closed after disconnecting", () => {
  const live = connect();
  live.disconnect();
  vi.advanceTimersByTime(60_000);
  expect(FakeSocket.all).toHaveLength(1);
});
