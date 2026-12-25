// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Chat methods and events of docs/design/03 - Protocol.md › Chats, as the chat view uses them. */

export interface Item {
  text: string;
  done: boolean;
}

export interface Attachment {
  kind: "file" | "image";
  path: string;
}

/** One entry of the `/` list (`farmhand.chat.commands`). */
export interface SlashCommand {
  /** Without the slash. */
  name: string;
  /** Where it came from: Claude Code's own list, or the profile's or the project's folder. */
  source: "claude" | "profile" | "project";
  kind?: "command" | "skill";
}

export interface UserMessage {
  text: string;
  attachments: Attachment[];
  mentions: string[];
}

export type ChatEvent =
  | { kind: "user"; text: string; attachments: Attachment[] }
  | { kind: "textDelta"; messageId: string; text: string }
  | { kind: "text"; messageId: string; markdown: string }
  | { kind: "toolUse"; id: string; name: string; input: unknown; summary: string }
  | { kind: "toolResult"; id: string; ok: boolean; summary: string; output: string }
  | { kind: "plan"; items: Item[] }
  | { kind: "tasks"; items: Item[] }
  | { kind: "permission"; requestId: string; tool: string; input: unknown; summary: string }
  | { kind: "usage"; inputTokens: number; outputTokens: number; contextPercent: number | null }
  | { kind: "unsupported"; raw: string };

/** The event `srctool.farmhand.profile.status`: a profile's sign-in changed (FR-37). */
export interface ProfileStatusEvent {
  profileId: string;
  signedIn: boolean;
  /** Set when "Sign in again" ended without signing in. */
  signInFailed?: boolean;
}

export type RunState = "starting" | "running" | "waiting" | "idle" | "exited";

export interface ChatStateEvent {
  chatId: string;
  state: RunState;
  exitCode?: number | null;
  /** The last lines the process wrote to stderr, set when it exited without finishing a turn. */
  stderrTail?: string[];
}

/**
 * `farmhand.chat.draft` (FR-26): what a chat view has not sent, and the chat it is in, so the view of
 * the other mode carries on. `{save}` keeps it; `{}` answers `{draft}`.
 */
export interface ChatDraft {
  chatId: string | null;
  sessionId: string | null;
  profileId: string;
  profileName: string;
  signInCommand: string;
  root: string;
  text: string;
  attachments: Attachment[];
  /** The surface that saved it (FR-26); a view takes over only the other one's draft. */
  surface: Surface;
  /** How far the chat was scrolled, in px. */
  scroll: number;
}

/** Where the chat is used (FR-26, FH-6). */
export type Surface = "workbench" | "companion";

/** `farmhand.mode.set {mode}`: a view says which surface is now in use. */
export const MODE_METHOD = "farmhand.mode.set";

export const DRAFT_METHOD = "farmhand.chat.draft";

/** The error codes of the Protocol's Errors table that the chat view reacts to. */
export const ErrorCodes = {
  claudeNotFound: "farmhand-claude-find-notFound",
  claudeTooOld: "farmhand-claude-version-tooOld",
  signedOut: "farmhand-claude-auth-signedOut",
  runExited: "farmhand-chat-run-exited",
  profileFolderMissing: "farmhand-profile-folder-missing",
  /** A message the chat refuses, such as an image that is too big or not an image. */
  messageUnsupported: "farmhand-chat-message-unsupported",
} as const;

/** What a view needs from the host: calls to the sidecar. The Croft SDK's client implements it. */
export interface ChatHost {
  call<T>(method: string, params?: unknown): Promise<T>;
}

export type PermissionAnswer = "allowOnce" | "allowChat" | "deny";

/** `farmhand.chat.permission`: the permission card's answer (FR-6). `applied` is false when the request is gone. */
export interface PermissionParams {
  chatId: string;
  requestId: string;
  answer: PermissionAnswer;
}

export interface PermissionResult {
  applied: boolean;
}
