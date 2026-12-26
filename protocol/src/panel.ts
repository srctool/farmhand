// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Methods of docs/design/03 - Protocol.md › Chats that the session panel calls (FR-15 to FR-17). */

/** `farmhand.chat.folders`: the working folder and the folders added in the panel. */
export interface ChatFolders {
  root: string;
  added: string[];
}

/** `farmhand.chat.addFolder` result. They reach Claude Code at the chat's next process start. */
export interface AddedFolders {
  added: string[];
}

/** `farmhand.chat.context`; the fields are null until Claude Code has reported a turn. */
export interface ChatContext {
  usedTokens: number | null;
  windowTokens: number | null;
  percent: number | null;
}

export type ConnectorStatus = "connected" | "failed" | "needs-auth" | "pending";

export interface Connector {
  name: string;
  status: ConnectorStatus | string;
  needsSignIn: boolean;
  tools: number;
}

/** `farmhand.chat.connectors` result. */
export interface ChatConnectors {
  servers: Connector[];
}

export const PanelMethods = {
  folders: "farmhand.chat.folders",
  addFolder: "farmhand.chat.addFolder",
  context: "farmhand.chat.context",
  compact: "farmhand.chat.compact",
  connectors: "farmhand.chat.connectors",
  outputs: "farmhand.chat.outputs",
} as const;

export const FOLDER_REFUSED = "farmhand-chat-folder-refused";
