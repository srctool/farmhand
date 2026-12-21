// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 Croft contributors

/**
 * JSON-RPC 2.0 over any {@link Transport}: the same peer serves a view (over
 * `postMessage`) and a Node or Bun sidecar (over stdio). Spec: Plugin API › Transport.
 */

import type { Id, MethodName, MethodTypes } from "./generated/api.js";

/** The shared JSON-RPC error codes (Plugin API › Errors). */
export const ErrorCode = {
  ParseError: -32700,
  InvalidRequest: -32600,
  MethodNotFound: -32601,
  InvalidParams: -32602,
  InternalError: -32603,
  PermissionDenied: -32000,
  Cancelled: -32001,
  NotFound: -32002,
  Conflict: -32003,
  NotAvailable: -32004,
  ApiVersionTooOld: -32005,
} as const;

/** The first and last code of the sprouts' own range. */
export const SPROUT_ERROR_RANGE = { first: -32010, last: -32099 } as const;

/** The JSON-RPC `error` object on the wire. */
export interface WireError {
  code: number;
  message: string;
  /** Conventionally `{ code?: string; detail?: string }`. */
  data?: unknown;
}

/** One JSON-RPC message on the wire. Views may leave out `jsonrpc`; this SDK always sends it. */
export interface WireMessage {
  jsonrpc?: "2.0";
  id?: Id | null;
  method?: string;
  params?: unknown;
  result?: unknown;
  error?: WireError;
}

/** An error response, or a handler's failure, as a JavaScript error. */
export class RpcError extends Error {
  readonly code: number;
  readonly data: unknown;

  constructor(code: number, message: string, data?: unknown) {
    super(message);
    this.name = "RpcError";
    this.code = code;
    this.data = data;
  }

  /** `data.code`: the stable `module-layer-function-type` code, when the peer sent one. */
  get errorCode(): string | undefined {
    const data = this.data;
    if (
      typeof data === "object" &&
      data !== null &&
      "code" in data &&
      typeof data.code === "string"
    ) {
      return data.code;
    }
    return undefined;
  }

  toWire(): WireError {
    return this.data === undefined
      ? { code: this.code, message: this.message }
      : { code: this.code, message: this.message, data: this.data };
  }
}

/** Where messages go: `postMessage`, stdio, an in-memory pipe in tests. */
export interface Transport {
  send(message: WireMessage): void;
  onMessage(listener: (message: unknown) => void): void;
  onClose(listener: () => void): void;
  close(): void;
}

/** What a request handler can see besides the params. */
export interface HandlerContext {
  /** Aborted when the caller sends `$/cancelRequest`. */
  signal: AbortSignal;
}

export interface RequestOptions {
  /** Abort to cancel: sends `$/cancelRequest` and rejects with {@link ErrorCode.Cancelled}. */
  signal?: AbortSignal;
}

type Handler = (params: unknown, context: HandlerContext) => unknown;
/** Serves every request no `handle` call claimed: how a host or a proxy answers any method. */
type FallbackHandler = (method: string, params: unknown, context: HandlerContext) => unknown;
type NotificationHandler = (params: unknown) => void;

type ParamsArgs<M extends MethodName> = MethodTypes[M]["params"] extends undefined
  ? [params?: undefined, options?: RequestOptions]
  : [params: MethodTypes[M]["params"], options?: RequestOptions];

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isId(value: unknown): value is Id {
  return typeof value === "number" || typeof value === "string";
}

/** Sends requests and notifications, serves the other side's, and honours cancellation. */
export class RpcPeer {
  readonly #transport: Transport;
  #nextId = 1;
  #closed = false;
  readonly #pending = new Map<
    Id,
    { resolve: (value: unknown) => void; reject: (error: Error) => void }
  >();
  readonly #handlers = new Map<string, Handler>();
  readonly #notificationHandlers = new Map<string, NotificationHandler>();
  #fallback: FallbackHandler | undefined;
  readonly #inflight = new Map<Id, AbortController>();

  constructor(transport: Transport) {
    this.#transport = transport;
    transport.onMessage((message) => this.#receive(message));
    transport.onClose(() => this.#fail("the connection closed"));
  }

  /** Calls a method of the plugin API; typed from the schemas for known names. */
  request<M extends MethodName>(
    method: M,
    ...args: ParamsArgs<M>
  ): Promise<MethodTypes[M]["result"]>;
  /** Calls any method, for a sprout's own methods. */
  request(method: string, params?: unknown, options?: RequestOptions): Promise<unknown>;
  request(method: string, params?: unknown, options?: RequestOptions): Promise<unknown> {
    if (this.#closed) {
      return Promise.reject(new RpcError(ErrorCode.InternalError, "the connection is closed"));
    }
    const signal = options?.signal;
    if (signal?.aborted) {
      return Promise.reject(new RpcError(ErrorCode.Cancelled, "cancelled"));
    }
    const id = this.#nextId++;
    return new Promise((resolve, reject) => {
      const onAbort = () => {
        if (this.#pending.delete(id)) {
          this.#send({ method: "$/cancelRequest", params: { id } });
          reject(new RpcError(ErrorCode.Cancelled, "cancelled"));
        }
      };
      signal?.addEventListener("abort", onAbort, { once: true });
      const done = () => signal?.removeEventListener("abort", onAbort);
      this.#pending.set(id, {
        resolve: (value) => {
          done();
          resolve(value);
        },
        reject: (error) => {
          done();
          reject(error);
        },
      });
      this.#send(params === undefined ? { id, method } : { id, method, params });
    });
  }

  /** Sends a notification; nothing answers it. */
  notify<M extends MethodName>(
    method: M,
    ...args: ParamsArgs<M> extends [infer P, ...unknown[]] ? [P] : [params?: undefined]
  ): void;
  notify(method: string, params?: unknown): void;
  notify(method: string, params?: unknown): void {
    this.#send(params === undefined ? { method } : { method, params });
  }

  /** Serves a request. The return value (or the promise's) is the result; a thrown {@link RpcError} is the error. */
  handle<M extends MethodName>(
    method: M,
    handler: (
      params: MethodTypes[M]["params"],
      context: HandlerContext,
    ) => MethodTypes[M]["result"] | Promise<MethodTypes[M]["result"]>,
  ): this;
  handle(method: string, handler: (params: unknown, context: HandlerContext) => unknown): this;
  handle(method: string, handler: Handler): this {
    this.#handlers.set(method, handler);
    return this;
  }

  /** Serves every request that has no `handle` of its own; without one they get -32601. */
  fallback(handler: FallbackHandler): this {
    this.#fallback = handler;
    return this;
  }

  /** Serves a notification. */
  onNotification<M extends MethodName>(
    method: M,
    handler: (params: MethodTypes[M]["params"]) => void,
  ): this;
  onNotification(method: string, handler: (params: unknown) => void): this;
  onNotification(method: string, handler: NotificationHandler): this {
    this.#notificationHandlers.set(method, handler);
    return this;
  }

  /** Closes the transport and fails every request still waiting. */
  close(): void {
    this.#transport.close();
    this.#fail("the connection closed");
  }

  #send(message: WireMessage): void {
    if (this.#closed) return;
    this.#transport.send({ jsonrpc: "2.0", ...message });
  }

  #fail(reason: string): void {
    if (this.#closed) return;
    this.#closed = true;
    for (const controller of this.#inflight.values()) controller.abort();
    this.#inflight.clear();
    const pending = [...this.#pending.values()];
    this.#pending.clear();
    for (const waiting of pending) {
      waiting.reject(
        new RpcError(ErrorCode.InternalError, reason, { code: "srctool-sprout-peer-closed" }),
      );
    }
  }

  #receive(message: unknown): void {
    if (!isObject(message)) return;
    const id = message.id;
    const method = message.method;
    if (typeof method === "string") {
      if (id === undefined) {
        this.#notification(method, message.params);
      } else if (isId(id)) {
        void this.#request(id, method, message.params);
      } else {
        this.#reply({
          id: null,
          error: {
            code: ErrorCode.InvalidRequest,
            message: "a request id must be an integer or a string",
          },
        });
      }
      return;
    }
    if (isId(id) && ("result" in message || "error" in message)) {
      this.#response(id, message);
    } else if (id !== undefined) {
      this.#reply({
        id: isId(id) ? id : null,
        error: { code: ErrorCode.InvalidRequest, message: "not a request or a response" },
      });
    }
  }

  #reply(message: WireMessage): void {
    this.#send(message);
  }

  #response(id: Id, message: Record<string, unknown>): void {
    const waiting = this.#pending.get(id);
    if (!waiting) return;
    this.#pending.delete(id);
    const error = message.error;
    if (isObject(error) && typeof error.code === "number") {
      waiting.reject(
        new RpcError(
          error.code,
          typeof error.message === "string" ? error.message : "",
          error.data,
        ),
      );
    } else {
      waiting.resolve(message.result);
    }
  }

  #notification(method: string, params: unknown): void {
    if (method === "$/cancelRequest") {
      if (isObject(params) && isId(params.id)) this.#cancel(params.id);
      return;
    }
    try {
      this.#notificationHandlers.get(method)?.(params);
    } catch {
      // A notification has no answer; a failing handler can't be reported to the sender.
    }
  }

  #cancel(id: Id): void {
    const controller = this.#inflight.get(id);
    if (!controller) return;
    // Whoever removes the entry first answers, so a request is never answered twice.
    this.#inflight.delete(id);
    controller.abort();
    this.#reply({ id, error: { code: ErrorCode.Cancelled, message: "Cancelled" } });
  }

  async #request(id: Id, method: string, params: unknown): Promise<void> {
    const own = this.#handlers.get(method);
    const fallback = this.#fallback;
    const handler: Handler | undefined =
      own ?? (fallback ? (p, context) => fallback(method, p, context) : undefined);
    if (!handler) {
      this.#reply({
        id,
        error: {
          code: ErrorCode.MethodNotFound,
          message: `This sprout doesn't serve ${method}.`,
          data: { code: "srctool-sprout-peer-methodNotFound" },
        },
      });
      return;
    }
    const controller = new AbortController();
    this.#inflight.set(id, controller);
    try {
      const result = await handler(params, { signal: controller.signal });
      if (this.#inflight.delete(id))
        this.#reply({ id, result: result === undefined ? null : result });
    } catch (error) {
      if (!this.#inflight.delete(id)) return;
      const rpcError =
        error instanceof RpcError
          ? error
          : new RpcError(ErrorCode.InternalError, "Internal error", {
              code: "srctool-sprout-peer-handlerFailed",
              detail: error instanceof Error ? error.message : String(error),
            });
      this.#reply({ id, error: rpcError.toWire() });
    }
  }
}
