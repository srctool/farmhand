// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The background helper's keep-awake setting and status (FR-32, FH-12; M2-8). */

/** `farmhand.helper.status` result, and the payload of the `srctool.farmhand.helper.status` event. */
export interface HelperStatus {
  /** Whether any Remote Control process of the helper is running. */
  running: boolean;
  /** Whether keep-awake is on (the Mac stays awake while the helper runs). */
  keepAwake: boolean;
}

/** `farmhand.helper.setKeepAwake` params. */
export interface SetKeepAwakeParams {
  on: boolean;
}

/** `farmhand.helper.setKeepAwake` result. */
export interface SetKeepAwakeResult {
  keepAwake: boolean;
}

export const HelperMethods = {
  status: "farmhand.helper.status",
  setKeepAwake: "farmhand.helper.setKeepAwake",
} as const;

/** Sent on each change of the helper's state, never on an unchanged one. */
export const HelperEvents = {
  status: "srctool.farmhand.helper.status",
} as const;
