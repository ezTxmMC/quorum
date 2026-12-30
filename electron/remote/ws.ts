import { createHash } from 'node:crypto';
import { createServer, type IncomingMessage, type Server } from 'node:http';
import type { Duplex } from 'node:stream';

const WS_GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';
const MAX_PAYLOAD = 32 * 1024 * 1024;
const TCP_KEEPALIVE_MS = 15_000;

export interface WsConnection {
  send(text: string): void;
  close(code?: number, reason?: string): void;
  onMessage(handler: (text: string) => void): void;
  onClose(handler: () => void): void;
}

function encodeFrame(opcode: number, payload: Buffer): Buffer {
  const len = payload.length;
  if (len < 126) {
    const out = Buffer.allocUnsafe(2 + len);
    out[0] = 0x80 | opcode;
    out[1] = len;
    payload.copy(out, 2);
    return out;
  }
  if (len < 65536) {
    const out = Buffer.allocUnsafe(4 + len);
    out[0] = 0x80 | opcode;
    out[1] = 126;
    out.writeUInt16BE(len, 2);
    payload.copy(out, 4);
    return out;
  }
  const out = Buffer.allocUnsafe(10 + len);
  out[0] = 0x80 | opcode;
  out[1] = 127;
  out.writeBigUInt64BE(BigInt(len), 2);
  payload.copy(out, 10);
  return out;
}

function attachSocket(socket: Duplex, head?: Buffer): WsConnection {
  let buffer: Buffer = head && head.length > 0 ? Buffer.from(head) : Buffer.alloc(0);
  let fragments: Buffer[] = [];
  let closed = false;
  const messageHandlers = new Set<(text: string) => void>();
  const closeHandlers = new Set<() => void>();

  if ('setNoDelay' in socket && typeof socket.setNoDelay === 'function') {
    socket.setNoDelay(true);
  }
  if ('setKeepAlive' in socket && typeof socket.setKeepAlive === 'function') {
    socket.setKeepAlive(true, TCP_KEEPALIVE_MS);
  }

  const emitClose = () => {
    if (closed) {
      return;
    }
    closed = true;
    for (const handler of closeHandlers) {
      handler();
    }
    closeHandlers.clear();
    messageHandlers.clear();
  };

  const writeRaw = (frame: Buffer) => {
    if (closed || socket.destroyed) {
      return;
    }
    try {
      socket.write(frame);
    } catch {
      emitClose();
    }
  };

  const close = (code = 1000, reason = '') => {
    if (closed) {
      return;
    }
    const reasonBuf = Buffer.from(reason, 'utf8');
    const body = Buffer.allocUnsafe(2 + reasonBuf.length);
    body.writeUInt16BE(code, 0);
    reasonBuf.copy(body, 2);
    writeRaw(encodeFrame(0x8, body));
    socket.end();
    emitClose();
  };

  const parseFrames = () => {
    while (buffer.length >= 2) {
      const first = buffer[0];
      const second = buffer[1];
      const fin = (first & 0x80) !== 0;
      const opcode = first & 0x0f;
      const masked = (second & 0x80) !== 0;
      let length = second & 0x7f;
      let offset = 2;

      if (length === 126) {
        if (buffer.length < 4) {
          return;
        }
        length = buffer.readUInt16BE(2);
        offset = 4;
      } else if (length === 127) {
        if (buffer.length < 10) {
          return;
        }
        const big = buffer.readBigUInt64BE(2);
        if (big > BigInt(MAX_PAYLOAD)) {
          close(1009, 'Message too large');
          return;
        }
        length = Number(big);
        offset = 10;
      }

      if (length > MAX_PAYLOAD) {
        close(1009, 'Message too large');
        return;
      }

      const maskSize = masked ? 4 : 0;
      const frameEnd = offset + maskSize + length;
      if (buffer.length < frameEnd) {
        return;
      }

      const payload = Buffer.allocUnsafe(length);
      if (masked) {
        const mask = buffer.subarray(offset, offset + 4);
        const start = offset + 4;
        for (let i = 0; i < length; i++) {
          payload[i] = buffer[start + i] ^ mask[i & 3];
        }
      } else {
        buffer.copy(payload, 0, offset, offset + length);
      }
      buffer = frameEnd >= buffer.length ? Buffer.alloc(0) : buffer.subarray(frameEnd);

      if (opcode === 0x8) {
        close(1000);
        return;
      }
      if (opcode === 0x9) {
        writeRaw(encodeFrame(0xa, payload));
        continue;
      }
      if (opcode === 0xa) {
        continue;
      }
      if (opcode === 0x1 || opcode === 0x0) {
        fragments.push(payload);
        if (!fin) {
          continue;
        }
        const combined = fragments.length === 1 ? fragments[0] : Buffer.concat(fragments);
        fragments = [];
        const text = combined.toString('utf8');
        for (const handler of messageHandlers) {
          handler(text);
        }
      }
    }
  };

  socket.on('data', (chunk: Buffer) => {
    buffer = buffer.length ? Buffer.concat([buffer, chunk]) : chunk;
    parseFrames();
  });
  socket.on('close', emitClose);
  socket.on('error', emitClose);

  if (buffer.length > 0) {
    // Allow the caller to register onMessage listeners before draining pipelined upgrade bytes.
    queueMicrotask(() => {
      if (!closed) {
        parseFrames();
      }
    });
  }

  return {
    send(text: string) {
      writeRaw(encodeFrame(0x1, Buffer.from(text, 'utf8')));
    },
    close,
    onMessage(handler) {
      messageHandlers.add(handler);
    },
    onClose(handler) {
      closeHandlers.add(handler);
    },
  };
}

export interface SimpleWsServer {
  port: number;
  close(): Promise<void>;
}

/** Minimaler RFC-6455-WebSocket-Server über node:http ohne externe Abhängigkeiten. */
export function startWsServer(
  host: string,
  port: number,
  onConnection: (conn: WsConnection, req: IncomingMessage) => void,
  onHealth?: () => Record<string, unknown>,
): Promise<SimpleWsServer> {
  return new Promise((resolve, reject) => {
    const server: Server = createServer((req, res) => {
      if (req.url === '/health' && onHealth) {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(onHealth()));
        return;
      }
      res.writeHead(426, { 'content-type': 'text/plain' });
      res.end('Quorum Remote expects a WebSocket connection on /ws.');
    });

    server.on('upgrade', (req, socket, head) => {
      const key = req.headers['sec-websocket-key'];
      if (typeof key !== 'string' || !key) {
        socket.write('HTTP/1.1 400 Bad Request\r\n\r\n');
        socket.destroy();
        return;
      }
      const accept = createHash('sha1').update(`${key}${WS_GUID}`).digest('base64');
      socket.write(
        'HTTP/1.1 101 Switching Protocols\r\n' +
          'Upgrade: websocket\r\n' +
          'Connection: Upgrade\r\n' +
          `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
      );
      onConnection(attachSocket(socket, head), req);
    });

    server.once('error', reject);
    server.listen(port, host, () => {
      server.off('error', reject);
      const address = server.address();
      const boundPort = typeof address === 'object' && address ? address.port : port;
      resolve({
        port: boundPort,
        close: () => new Promise((done) => server.close(() => done())),
      });
    });
  });
}
