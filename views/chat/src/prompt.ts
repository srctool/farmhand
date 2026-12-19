// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The prompt box's logic (FR-12): keys, @ mentions, building the message. */

import type { UserMessage } from "@srctool/farmhand-protocol";

export type KeyAction = "send" | "newline" | "none";

/** Enter sends, Shift+Enter makes a new line; Enter during IME composition does neither. */
export function keyAction(key: string, shift: boolean, composing: boolean): KeyAction {
  if (key !== "Enter" || composing) return "none";
  return shift ? "newline" : "send";
}

/** The text after an `@` that starts a word and ends at the caret, or null when no mention is being typed. */
export function mentionQuery(text: string, caret: number): string | null {
  const before = text.slice(0, caret);
  const m = /(?:^|\s)@([^\s@]*)$/.exec(before);
  return m ? (m[1] ?? "") : null;
}

/** Replaces the mention being typed with the chosen path. */
export function insertMention(
  text: string,
  caret: number,
  path: string,
): { text: string; caret: number } {
  const before = text.slice(0, caret);
  const m = /(^|\s)@[^\s@]*$/.exec(before);
  if (!m) return { text, caret };
  const start = m.index + (m[1]?.length ?? 0);
  const inserted = `@${path} `;
  return {
    text: before.slice(0, start) + inserted + text.slice(caret),
    caret: start + inserted.length,
  };
}

/** `@path` words that were picked from the file list become mentions. Only paths in `known` count. */
export function buildMessage(text: string, known: ReadonlySet<string>): UserMessage | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  const mentions = [...trimmed.matchAll(/(?:^|\s)@(\S+)/g)]
    .map((m) => m[1] ?? "")
    .filter((p) => known.has(p));
  return { text: trimmed, attachments: [], mentions: [...new Set(mentions)] };
}

/** The line to copy for "Open in terminal" (04 - UI Specification › Header). */
export function resumeCommand(sessionId: string, configDir: string | null): string {
  const q = (s: string) => (/^[\w./@:-]+$/.test(s) ? s : `'${s.replaceAll("'", "'\\''")}'`);
  const prefix = configDir ? `CLAUDE_CONFIG_DIR=${q(configDir)} ` : "";
  return `${prefix}claude --resume ${q(sessionId)}`;
}
