// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Turns the stream of ChatEvents into what the message list shows (F1: FR-3 to FR-6). */

import type { Attachment, ChatEvent, Item } from "@srctool/farmhand-protocol";

export type Entry =
  | { type: "user"; text: string; attachments: Attachment[] }
  | { type: "assistant"; messageId: string; text: string; streaming: boolean }
  | {
      type: "tool";
      id: string;
      name: string;
      input: unknown;
      summary: string;
      result: null | { ok: boolean; summary: string; output: string };
    }
  | { type: "checklist"; kind: "plan" | "tasks"; items: Item[] }
  | {
      type: "permission";
      requestId: string;
      tool: string;
      input: unknown;
      summary: string;
      /** Set once the user answered, so the card stops asking. */
      answered: boolean;
    }
  | { type: "unsupported"; raw: string };

export interface Usage {
  inputTokens: number;
  outputTokens: number;
  contextPercent: number | null;
}

export interface Transcript {
  entries: Entry[];
  usage: Usage | null;
}

export const emptyTranscript = (): Transcript => ({ entries: [], usage: null });

/** Applies one event. Returns a new transcript; the old one is never changed. */
export function apply(t: Transcript, e: ChatEvent): Transcript {
  const entries = [...t.entries];
  switch (e.kind) {
    case "user":
      entries.push({ type: "user", text: e.text, attachments: e.attachments });
      break;
    case "textDelta": {
      const i = entries.findIndex((x) => x.type === "assistant" && x.messageId === e.messageId);
      const cur = i >= 0 ? entries[i] : undefined;
      if (cur?.type === "assistant") entries[i] = { ...cur, text: cur.text + e.text };
      else
        entries.push({ type: "assistant", messageId: e.messageId, text: e.text, streaming: true });
      break;
    }
    case "text": {
      // The completed message replaces what the deltas built, so a lost delta never shows.
      const i = entries.findIndex((x) => x.type === "assistant" && x.messageId === e.messageId);
      const done: Entry = {
        type: "assistant",
        messageId: e.messageId,
        text: e.markdown,
        streaming: false,
      };
      if (i >= 0) entries[i] = done;
      else entries.push(done);
      break;
    }
    case "toolUse":
      entries.push({
        type: "tool",
        id: e.id,
        name: e.name,
        input: e.input,
        summary: e.summary,
        result: null,
      });
      break;
    case "toolResult": {
      const i = entries.findIndex((x) => x.type === "tool" && x.id === e.id);
      const cur = i >= 0 ? entries[i] : undefined;
      if (cur?.type === "tool") {
        entries[i] = { ...cur, result: { ok: e.ok, summary: e.summary, output: e.output } };
      }
      break;
    }
    case "plan":
    case "tasks": {
      // A checklist is one living row: a newer list of the same kind replaces the older.
      const i = entries.findIndex((x) => x.type === "checklist" && x.kind === e.kind);
      const row: Entry = { type: "checklist", kind: e.kind, items: e.items };
      if (i >= 0) entries[i] = row;
      else entries.push(row);
      break;
    }
    case "permission":
      entries.push({
        type: "permission",
        requestId: e.requestId,
        tool: e.tool,
        input: e.input,
        summary: e.summary,
        answered: false,
      });
      break;
    case "usage":
      return {
        entries,
        usage: {
          inputTokens: e.inputTokens,
          outputTokens: e.outputTokens,
          contextPercent: e.contextPercent,
        },
      };
    case "unsupported":
      entries.push({ type: "unsupported", raw: e.raw });
      break;
  }
  return { entries, usage: t.usage };
}

export function replay(events: ChatEvent[]): Transcript {
  return events.reduce(apply, emptyTranscript());
}

/** Marks a permission card answered. */
export function markAnswered(t: Transcript, requestId: string): Transcript {
  return {
    ...t,
    entries: t.entries.map((x) =>
      x.type === "permission" && x.requestId === requestId ? { ...x, answered: true } : x,
    ),
  };
}

/** The permission card the user is being asked about now, if any. */
export function pendingPermission(t: Transcript): (Entry & { type: "permission" }) | null {
  for (let i = t.entries.length - 1; i >= 0; i--) {
    const x = t.entries[i];
    if (x?.type === "permission" && !x.answered) return x;
  }
  return null;
}
