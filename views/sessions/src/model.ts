// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The session list's logic, free of the DOM so it can be tested (FR-9, FR-10, FR-11). */

import type { SessionSummary } from "@srctool/farmhand-protocol";

export interface Group {
  /** "Pinned", "Today", "Yesterday", a weekday within the last week, else the date. */
  label: string;
  sessions: SessionSummary[];
}

const DAY = 86_400_000;

function startOfDay(t: number): number {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

/** The label of the day a session was last active, relative to `now` in local time. */
export function dayLabel(iso: string | null, now: number): string {
  if (!iso) return "Earlier";
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return "Earlier";
  const days = Math.round((startOfDay(now) - startOfDay(t)) / DAY);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  const d = new Date(t);
  if (days < 7) return d.toLocaleDateString("en-US", { weekday: "long" });
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Pinned sessions first, then one group per day, newest first (FR-9). */
export function groupByDay(sessions: SessionSummary[], now: number): Group[] {
  const byTime = (a: SessionSummary, b: SessionSummary) =>
    (Date.parse(b.lastActivity ?? "") || 0) - (Date.parse(a.lastActivity ?? "") || 0) ||
    a.id.localeCompare(b.id);
  const sorted = [...sessions].sort(byTime);
  const groups: Group[] = [];
  const pinned = sorted.filter((s) => s.pinned);
  if (pinned.length > 0) groups.push({ label: "Pinned", sessions: pinned });
  for (const s of sorted.filter((s) => !s.pinned)) {
    const label = dayLabel(s.lastActivity, now);
    const last = groups[groups.length - 1];
    if (last && last.label === label) last.sessions.push(s);
    else groups.push({ label, sessions: [s] });
  }
  return groups;
}

/**
 * Search, case-insensitive; every word must appear in the title (FR-11). `textMatches` holds the ids
 * the sidecar found by the text of the chat, which are shown as well.
 */
export function filterByTitle(
  sessions: SessionSummary[],
  query: string,
  textMatches: ReadonlySet<string> = new Set(),
): SessionSummary[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return sessions;
  return sessions.filter((s) => {
    const title = s.title.toLowerCase();
    return words.every((w) => title.includes(w)) || textMatches.has(s.id);
  });
}

export function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}
