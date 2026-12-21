// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 Croft contributors

/**
 * `Content-Length` framing for sidecars over stdio, as in LSP. The same rules as the Rust
 * codec in `croft-protocol` (Plugin API › Transport): ASCII header lines ending in CRLF, an
 * empty line, then exactly `Content-Length` bytes of UTF-8 JSON. `Content-Length` is
 * required; other headers are accepted and ignored. Pure: no Node imports, so it runs in
 * Node, Bun and Deno.
 */

/** Largest frame body accepted or written by default: 16 MiB. */
export const DEFAULT_MAX_FRAME_LEN = 16 * 1024 * 1024;

/** Largest header block accepted. */
export const MAX_HEADER_LEN = 8 * 1024;

/** A framing failure; the stream is out of step and the connection must be closed. */
export class FrameError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "FrameError";
    this.code = code;
  }
}

const encoder = new TextEncoder();

/** Wraps a JSON body in one frame. */
export function encodeFrame(
  body: string | Uint8Array,
  maxFrameLen = DEFAULT_MAX_FRAME_LEN,
): Uint8Array {
  const bytes = typeof body === "string" ? encoder.encode(body) : body;
  if (bytes.length > maxFrameLen) {
    throw new FrameError(
      "croft-protocol-framing-frameTooLarge",
      `a frame of ${bytes.length} bytes is over the limit of ${maxFrameLen} bytes`,
    );
  }
  const header = encoder.encode(`Content-Length: ${bytes.length}\r\n\r\n`);
  const frame = new Uint8Array(header.length + bytes.length);
  frame.set(header, 0);
  frame.set(bytes, header.length);
  return frame;
}

const HEADER_END = [13, 10, 13, 10];

function indexOfHeaderEnd(buffer: Uint8Array, length: number): number {
  for (let i = 0; i + 3 < length; i++) {
    if (
      buffer[i] === HEADER_END[0] &&
      buffer[i + 1] === HEADER_END[1] &&
      buffer[i + 2] === HEADER_END[2] &&
      buffer[i + 3] === HEADER_END[3]
    ) {
      return i;
    }
  }
  return -1;
}

const isTokenChar = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;

function parseHeader(block: Uint8Array): number {
  for (const byte of block) {
    if (byte > 127) {
      throw new FrameError("croft-protocol-framing-malformedHeader", "the header isn't ASCII");
    }
  }
  const text = new TextDecoder().decode(block);
  let length: number | undefined;
  for (const line of text.split("\r\n")) {
    const colon = line.indexOf(":");
    if (colon < 0) {
      throw new FrameError(
        "croft-protocol-framing-malformedHeader",
        `malformed header line: ${JSON.stringify(line)}`,
      );
    }
    const name = line.slice(0, colon);
    if (!isTokenChar.test(name)) {
      throw new FrameError(
        "croft-protocol-framing-malformedHeader",
        `malformed header line: ${JSON.stringify(line)}`,
      );
    }
    if (name.toLowerCase() !== "content-length") continue;
    const value = line.slice(colon + 1).trim();
    if (!/^[0-9]+$/.test(value) || !Number.isSafeInteger(Number(value))) {
      throw new FrameError(
        "croft-protocol-framing-invalidContentLength",
        `Content-Length isn't a length: ${JSON.stringify(value)}`,
      );
    }
    if (length !== undefined) {
      throw new FrameError(
        "croft-protocol-framing-duplicateContentLength",
        "the frame has two Content-Length headers",
      );
    }
    length = Number(value);
  }
  if (length === undefined) {
    throw new FrameError(
      "croft-protocol-framing-missingContentLength",
      "the frame has no Content-Length header",
    );
  }
  return length;
}

/** Splits a byte stream into frame bodies, in any split of the bytes. */
export class FrameDecoder {
  readonly #maxFrameLen: number;
  #buffer = new Uint8Array(0);
  #bodyLen: number | undefined;

  constructor(maxFrameLen = DEFAULT_MAX_FRAME_LEN) {
    this.#maxFrameLen = maxFrameLen;
  }

  /** Adds bytes and returns every frame body now complete. Throws a {@link FrameError}. */
  push(chunk: Uint8Array): Uint8Array[] {
    const merged = new Uint8Array(this.#buffer.length + chunk.length);
    merged.set(this.#buffer, 0);
    merged.set(chunk, this.#buffer.length);
    this.#buffer = merged;

    const bodies: Uint8Array[] = [];
    for (;;) {
      if (this.#bodyLen === undefined) {
        const end = indexOfHeaderEnd(this.#buffer, this.#buffer.length);
        if (end < 0) {
          if (this.#buffer.length > MAX_HEADER_LEN) {
            throw new FrameError(
              "croft-protocol-framing-headerTooLarge",
              `the header block is over ${MAX_HEADER_LEN} bytes`,
            );
          }
          break;
        }
        if (end > MAX_HEADER_LEN) {
          throw new FrameError(
            "croft-protocol-framing-headerTooLarge",
            `the header block is over ${MAX_HEADER_LEN} bytes`,
          );
        }
        const length = parseHeader(this.#buffer.subarray(0, end));
        // Refuse before buffering the body, so an oversized frame costs nothing.
        if (length > this.#maxFrameLen) {
          throw new FrameError(
            "croft-protocol-framing-frameTooLarge",
            `a frame of ${length} bytes is over the limit of ${this.#maxFrameLen} bytes`,
          );
        }
        this.#buffer = this.#buffer.slice(end + HEADER_END.length);
        this.#bodyLen = length;
      }
      if (this.#buffer.length < this.#bodyLen) break;
      bodies.push(this.#buffer.slice(0, this.#bodyLen));
      this.#buffer = this.#buffer.slice(this.#bodyLen);
      this.#bodyLen = undefined;
    }
    return bodies;
  }
}
