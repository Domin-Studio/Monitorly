import { createHash } from "node:crypto";
import type { IncomingMessage } from "node:http";
import type { Duplex } from "node:stream";

export interface MockSocket {
  send(message: unknown): void;
  close(): void;
}

/** Just enough of RFC 6455 to push short text frames; the live endpoint never receives anything. */
export function accept(request: IncomingMessage, socket: Duplex, onClose: () => void): MockSocket {
  const key = createHash("sha1")
    .update(`${request.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
    .digest("base64");
  socket.write(
    `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${key}\r\n\r\n`,
  );
  socket.on("data", (chunk: Buffer) => {
    if ((chunk[0] & 0x0f) === 8) socket.end();
  });
  socket.on("close", onClose);
  socket.on("error", onClose);
  return {
    send(message) {
      const payload = Buffer.from(JSON.stringify(message));
      const header =
        payload.length < 126
          ? Buffer.from([0x81, payload.length])
          : Buffer.from([0x81, 126, payload.length >> 8, payload.length & 255]);
      socket.write(Buffer.concat([header, payload]));
    },
    close: () => socket.end(),
  };
}
