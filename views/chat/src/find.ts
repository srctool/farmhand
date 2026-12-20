// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Find in this chat (`⌘F`, UI spec › Keys): which messages hold the words, and which one is current. */

import type { Entry, Transcript } from "./transcript.js";

export interface FindState {
  open: boolean;
  query: string;
  /** Index into the matches, not into the transcript. */
  current: number;
}

export const closedFind = (): FindState => ({ open: false, query: "", current: 0 });

/** The text of one message that a search looks in. Tool output is included: people search for it. */
function textOf(e: Entry): string {
  switch (e.type) {
    case "user":
    case "assistant":
      return e.text;
    case "tool":
      return `${e.name} ${e.summary} ${e.result?.summary ?? ""} ${e.result?.output ?? ""}`;
    case "checklist":
      return e.items.map((i) => i.text).join("\n");
    case "permission":
      return `${e.tool} ${e.summary}`;
    case "unsupported":
      return "";
  }
}

/** Indices of the entries that hold every word of `query`, case-insensitive. Empty query: none. */
export function findMatches(t: Transcript, query: string): number[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const hits: number[] = [];
  t.entries.forEach((e, i) => {
    const text = textOf(e).toLowerCase();
    if (words.every((w) => text.includes(w))) hits.push(i);
  });
  return hits;
}

/** The next or previous match, wrapping around. */
export function step(current: number, count: number, direction: 1 | -1): number {
  if (count === 0) return 0;
  return (current + direction + count) % count;
}
