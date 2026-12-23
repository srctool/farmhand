// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 Croft contributors

import type { ProtocolInitializeParams } from "./generated/api.js";
import { RpcPeer, type Transport } from "./rpc.js";
import { windowTransport } from "./transports.js";

export interface ViewOptions {
  /** Entries for the `capabilities` the view returns from `initialize`. */
  capabilities?: Record<string, unknown>;
}

/**
 * A sprout view's connection to the host. The host starts it the way it starts a sidecar:
 * after the frame loads it sends `initialize` (the sprout, field, device, locale and
 * theme), then `initialized`. `ready` settles with those params.
 */
export class ViewClient extends RpcPeer {
  /** What the host said in `initialize`; `undefined` until it has. */
  initialize: ProtocolInitializeParams | undefined;
  /** Settles when the host has sent `initialize`. */
  readonly ready: Promise<ProtocolInitializeParams>;

  constructor(transport: Transport, options: ViewOptions = {}) {
    super(transport);
    this.ready = new Promise((resolve) => {
      this.handle("initialize", (params) => {
        this.initialize ??= params;
        resolve(params);
        return { capabilities: options.capabilities ?? {} };
      });
    });
    this.handle("shutdown", () => null);
  }
}

/**
 * Connects a sprout view to the plugin API through the shell bridge (`postMessage`).
 * With no transport it uses the frame's parent window.
 *
 * ```ts
 * const croft = connectView();
 * await croft.ready;
 * const { projects } = await croft.request("projects.list");
 * ```
 */
export function connectView(
  transport: Transport = windowTransport(),
  options: ViewOptions = {},
): ViewClient {
  return new ViewClient(transport, options);
}
