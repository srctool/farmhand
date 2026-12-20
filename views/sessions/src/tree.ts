// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Child sessions grouped under their parent (FR-34, FH-14), and the day groups made of such families. */

import type { SessionSummary } from "@srctool/farmhand-protocol";
import { dayLabel, filterByTitle } from "./model.js";

export interface Row {
  session: SessionSummary;
  /** 0 for a top-level session, 1 for its child, and so on. */
  depth: number;
  /** How many sessions are below it (all depths), shown even when they are collapsed. */
  descendants: number;
  collapsed: boolean;
}

export interface FamilyGroup {
  label: string;
  rows: Row[];
}

const time = (s: SessionSummary): number => Date.parse(s.lastActivity ?? "") || 0;
const newestFirst = (a: SessionSummary, b: SessionSummary): number =>
  time(b) - time(a) || a.id.localeCompare(b.id);

/**
 * Groups `sessions` into days of families. A session whose parent is not in the list, or that would
 * make a loop, stays top-level. The search keeps a match together with its parents (for context)
 * and its children (they belong to it); while searching every family is open.
 */
export function groupFamilies(
  sessions: SessionSummary[],
  query: string,
  collapsed: ReadonlySet<string>,
  now: number,
  textMatches: ReadonlySet<string> = new Set(),
): FamilyGroup[] {
  const byId = new Map(sessions.map((s) => [s.id, s]));
  const parentOf = new Map<string, string>();
  for (const s of sessions) {
    const p = s.parentId;
    if (!p || p === s.id || !byId.has(p)) continue;
    // Walk up: a loop (a is b's parent and b is a's) must not hide both from the list.
    let up: string | undefined = p;
    const seen = new Set([s.id]);
    while (up && !seen.has(up)) {
      seen.add(up);
      up = parentOf.get(up) ?? byId.get(up)?.parentId;
      if (up && !byId.has(up)) up = undefined;
    }
    if (!up) parentOf.set(s.id, p);
  }
  const children = new Map<string, SessionSummary[]>();
  for (const s of sessions) {
    const p = parentOf.get(s.id);
    if (p) children.set(p, [...(children.get(p) ?? []), s]);
  }
  for (const list of children.values()) list.sort(newestFirst);

  const searching = query.trim() !== "";
  let keep: Set<string> | null = null;
  if (searching) {
    keep = new Set();
    const addDown = (id: string) => {
      keep?.add(id);
      for (const c of children.get(id) ?? []) addDown(c.id);
    };
    for (const m of filterByTitle(sessions, query, textMatches)) {
      addDown(m.id);
      for (let up = parentOf.get(m.id); up; up = parentOf.get(up)) keep.add(up);
    }
  }
  const visible = (s: SessionSummary) => keep === null || keep.has(s.id);

  const familyTime = (s: SessionSummary): number =>
    Math.max(time(s), ...(children.get(s.id) ?? []).filter(visible).map(familyTime));
  const count = (s: SessionSummary): number =>
    (children.get(s.id) ?? []).filter(visible).reduce((n, c) => n + 1 + count(c), 0);
  const rowsOf = (s: SessionSummary, depth: number): Row[] => {
    const isCollapsed = !searching && collapsed.has(s.id);
    const row: Row = { session: s, depth, descendants: count(s), collapsed: isCollapsed };
    if (isCollapsed) return [row];
    return [
      row,
      ...(children.get(s.id) ?? []).filter(visible).flatMap((c) => rowsOf(c, depth + 1)),
    ];
  };

  const roots = sessions.filter((s) => !parentOf.has(s.id) && visible(s));
  const order = (a: SessionSummary, b: SessionSummary) =>
    familyTime(b) - familyTime(a) || a.id.localeCompare(b.id);
  const groups: FamilyGroup[] = [];
  const pinned = roots.filter((s) => s.pinned).sort(order);
  if (pinned.length > 0)
    groups.push({ label: "Pinned", rows: pinned.flatMap((s) => rowsOf(s, 0)) });
  for (const s of roots.filter((r) => !r.pinned).sort(order)) {
    const t = familyTime(s);
    const label = dayLabel(t > 0 ? new Date(t).toISOString() : null, now);
    const last = groups[groups.length - 1];
    if (last && last.label === label) last.rows.push(...rowsOf(s, 0));
    else groups.push({ label, rows: rowsOf(s, 0) });
  }
  return groups;
}
