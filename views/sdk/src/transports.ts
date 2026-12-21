// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 Croft contributors

/** Transports for {@link RpcPeer} that need nothing from Node: `postMessage` and stdio frames. */

import { DEFAULT_MAX_FRAME_LEN, encodeFrame, FrameDecoder, FrameError } from "./framing.js";
import type { Transport, WireMessage } from "./rpc.js";

/** The end of a `MessagePort`, which `window` and `MessageChannel` ports both satisfy. */
export interface PortLike {
  postMessage(message: unknown): void;
  addEventListener(type: "message", listener: (event: { data: unknown }) => void): void;
  start?(): void;
  close?(): void;
}

/**
 * A view's connection to the shell bridge over a `MessagePort`: request
 * `{ id, method, params }`, response `{ id, result | error }`, notifications without `id`.
 * The bridge attaches the frame's sprout id itself, so the frame can't forge it.
 */
export function messagePortTransport(port: PortLike): Transport {
  const messageListeners: Array<(message: unknown) => void> = [];
  port.addEventListener("message", (event) => {
    for (const listener of messageListeners) listener(event.data);
  });
  port.start?.();
  return {
    send: (message) => port.postMessage(message),
    onMessage: (listener) => {
      messageListeners.push(listener);
    },
    onClose: () => {},
    close: () => port.close?.(),
  };
}

/** The parts of `window` the view transport uses. */
export interface WindowLike {
  parent: { postMessage(message: unknown, targetOrigin: string): void };
  addEventListener(
    type: "message",
    listener: (event: { data: unknown; source: unknown }) => void,
  ): void;
}

/**
 * A view's connection to the shell bridge through its parent window. A sandboxed frame
 * has an opaque origin, so it posts with target origin `*`; it only listens to messages
 * whose source is its parent, and the shell checks `event.source` on its side.
 */
export function windowTransport(win: WindowLike = globalThis as unknown as WindowLike): Transport {
  const listeners: Array<(message: unknown) => void> = [];
  win.addEventListener("message", (event) => {
    if (event.source !== win.parent) return;
    for (const listener of listeners) listener(event.data);
  });
  return {
    send: (message) => win.parent.postMessage(message, "*"),
    onMessage: (listener) => {
      listeners.push(listener);
    },
    onClose: () => {},
    close: () => {},
  };
}

/** A byte sink and a way to learn about bytes and the end of the stream: Node streams fit. */
export interface ByteSource {
  on(event: "data", listener: (chunk: Uint8Array) => void): unknown;
  on(event: "end" | "close", listener: () => void): unknown;
  on(event: "error", listener: (error: Error) => void): unknown;
}

export interface ByteSink {
  write(chunk: Uint8Array): unknown;
  end?(): unknown;
}

export interface StdioOptions {
  /** Refuse frames over this many bytes, both ways. */
  maxFrameLen?: number;
  /** Called with a framing failure, after which the transport closes. */
  onFrameError?: (error: FrameError) => void;
}

/**
 * JSON-RPC over `Content-Length`-framed bytes, for a Node or Bun sidecar's stdio, or the
 * host's side in tests. A bad body is dropped; bad framing closes the transport.
 */
export function stdioTransport(
  source: ByteSource,
  sink: ByteSink,
  options: StdioOptions = {},
): Transport {
  const maxFrameLen = options.maxFrameLen ?? DEFAULT_MAX_FRAME_LEN;
  const decoder = new FrameDecoder(maxFrameLen);
  const messageListeners: Array<(message: unknown) => void> = [];
  const closeListeners: Array<() => void> = [];
  let closed = false;
  const textDecoder = new TextDecoder();

  const close = () => {
    if (closed) return;
    closed = true;
    for (const listener of closeListeners) listener();
  };

  source.on("data", (chunk) => {
    if (closed) return;
    let bodies: Uint8Array[];
    try {
      bodies = decoder.push(chunk);
    } catch (error) {
      if (error instanceof FrameError) options.onFrameError?.(error);
      close();
      return;
    }
    for (const body of bodies) {
      let message: unknown;
      try {
        message = JSON.parse(textDecoder.decode(body));
      } catch {
        // Not JSON: the peer can't be told which request it was, so the body is dropped.
        continue;
      }
      for (const listener of messageListeners) listener(message);
    }
  });
  source.on("end", close);
  source.on("close", close);
  source.on("error", close);

  return {
    send: (message: WireMessage) => {
      if (closed) return;
      sink.write(encodeFrame(JSON.stringify(message), maxFrameLen));
    },
    onMessage: (listener) => {
      messageListeners.push(listener);
    },
    onClose: (listener) => {
      closeListeners.push(listener);
    },
    close: () => {
      sink.end?.();
      close();
    },
  };
}
