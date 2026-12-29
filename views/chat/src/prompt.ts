// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The prompt box's logic (FR-12): keys, @ mentions, building the message. */

import type { Ask, Attachment, SlashCommand, UserMessage } from "@srctool/farmhand-protocol";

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

/** The word after a `/` at the very start of the prompt, while the caret is still in it; else null. */
export function slashQuery(text: string, caret: number): string | null {
  const m = /^\/([^\s/]*)$/.exec(text.slice(0, caret));
  return m && !/\s/.test(text.slice(caret, caret + 1)) ? (m[1] ?? "") : null;
}

/** The commands that match what was typed after the `/`: names that start with it first, then those that hold it. */
export function matchCommands(
  all: readonly SlashCommand[],
  query: string,
  limit = 8,
): SlashCommand[] {
  const q = query.toLowerCase();
  const starts = all.filter((c) => c.name.toLowerCase().startsWith(q));
  const holds = all.filter(
    (c) => !c.name.toLowerCase().startsWith(q) && c.name.toLowerCase().includes(q),
  );
  return [...starts, ...holds].slice(0, limit);
}

/** `@path` words that were picked from the file list become mentions. Only paths in `known` count. */
export function buildMessage(
  text: string,
  known: ReadonlySet<string>,
  attachments: readonly Attachment[] = [],
): UserMessage | null {
  const trimmed = text.trim();
  // An image alone is a message: "what is this?" is often what the picture says.
  if (!trimmed && attachments.length === 0) return null;
  const mentions = [...trimmed.matchAll(/(?:^|\s)@(\S+)/g)]
    .map((m) => m[1] ?? "")
    .filter((p) => known.has(p));
  return { text: trimmed, attachments: [...attachments], mentions: [...new Set(mentions)] };
}

/** A reference to code as it goes into the prompt: where it is, then the code itself. */
export function askText(ask: Ask): string {
  const lines =
    ask.startLine === ask.endLine
      ? `line ${ask.startLine}`
      : `lines ${ask.startLine}–${ask.endLine}`;
  const notes = [ask.symbol, ask.unsaved ? "unsaved changes" : ""].filter(Boolean).join(", ");
  const where = `${ask.path}, ${lines}${notes ? ` (${notes})` : ""}`;
  if (!ask.text) return where;
  // A fence longer than any in the code, so the code cannot end it.
  const runs = ask.text.match(/`{3,}/g) ?? [];
  const fence = "`".repeat(Math.max(3, ...runs.map((r) => r.length + 1)));
  return `${where}\n${fence}${ask.languageId ?? ""}\n${ask.text.replace(/\n+$/, "")}\n${fence}`;
}

/** The line to copy for "Open in terminal" (04 - UI Specification › Header). */
export function resumeCommand(sessionId: string, configDir: string | null): string {
  const q = (s: string) => (/^[\w./@:-]+$/.test(s) ? s : `'${s.replaceAll("'", "'\\''")}'`);
  const prefix = configDir ? `CLAUDE_CONFIG_DIR=${q(configDir)} ` : "";
  return `${prefix}claude --resume ${q(sessionId)}`;
}
