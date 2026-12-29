// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Handoff between chats (FR-29): docs/design/03 - Protocol.md › Modes and handoff. */

export const HANDOFF_METHODS = {
  prepare: "farmhand.handoff.prepare",
  send: "farmhand.handoff.send",
} as const;

/** `farmhand.handoff.prepare`. */
export interface HandoffPrepare {
  fromChatId: string;
  /** Files of the source chat's folder, absolute or relative to it. */
  files: string[];
  note: string;
}

/** `farmhand.handoff.send`. */
export interface HandoffSend {
  handoffId: string;
  /** A new chat in the project at this Croft address, or a chat that is already there. */
  to: { profileId: string; root: string } | { chatId: string };
  /** A folder inside the other project; empty is its top. */
  destination: string;
}

export interface HandoffSent {
  chatId: string;
  /** Where each file went, inside the other project. */
  copied: string[];
}
