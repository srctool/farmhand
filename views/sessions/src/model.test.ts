// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { SessionSummary } from "@srctool/farmhand-protocol";
import { dayLabel, escapeHtml, filterByTitle, groupByDay } from "./model.js";

const NOW = new Date(2026, 11, 19, 15, 0, 0).getTime();
const at = (daysAgo: number, hour = 10) => new Date(2026, 11, 19 - daysAgo, hour).toISOString();
const s = (
  id: string,
  title: string,
  lastActivity: string | null,
  pinned = false,
): SessionSummary => ({
  id,
  title,
  pinned,
  lastActivity,
  state: "idle",
});

test("FR-9 sessions are grouped by day, newest first, with friendly labels", () => {
  const groups = groupByDay(
    [
      s("a", "Old", at(30)),
      s("b", "Today early", at(0, 8)),
      s("c", "Yesterday", at(1)),
      s("d", "Today late", at(0, 14)),
    ],
    NOW,
  );
  assert.deepEqual(
    groups.map((g) => [g.label, g.sessions.map((x) => x.id)]),
    [
      ["Today", ["d", "b"]],
      ["Yesterday", ["c"]],
      ["2026-11-19", ["a"]],
    ],
  );
});

test("FR-10 pinned sessions form the first group whatever their day", () => {
  const groups = groupByDay([s("a", "Old pinned", at(40), true), s("b", "New", at(0))], NOW);
  assert.deepEqual(
    groups.map((g) => g.label),
    ["Pinned", "Today"],
  );
  assert.equal(groups[0]?.sessions[0]?.id, "a");
});

test("FR-9 a day inside the last week is named by its weekday, older ones by date", () => {
  assert.equal(
    dayLabel(at(3), NOW),
    new Date(at(3)).toLocaleDateString("en-US", { weekday: "long" }),
  );
  assert.equal(dayLabel(at(7), NOW), "2026-12-12");
  assert.equal(dayLabel(null, NOW), "Earlier");
  assert.equal(dayLabel("not a date", NOW), "Earlier");
});

test("FR-9 sessions without a time go last, in a stable order", () => {
  const groups = groupByDay(
    [s("z", "No time", null), s("a", "No time either", null), s("m", "Now", at(0))],
    NOW,
  );
  assert.deepEqual(
    groups.map((g) => g.label),
    ["Today", "Earlier"],
  );
  assert.deepEqual(
    groups[1]?.sessions.map((x) => x.id),
    ["a", "z"],
  );
});

test("FR-11 title search needs every word, ignores case, and empty means everything", () => {
  const all = [
    s("a", "Fix the build", at(0)),
    s("b", "Plan the migration", at(0)),
    s("c", "Build docs", at(0)),
  ];
  assert.deepEqual(
    filterByTitle(all, "BUILD").map((x) => x.id),
    ["a", "c"],
  );
  assert.deepEqual(
    filterByTitle(all, "fix build").map((x) => x.id),
    ["a"],
  );
  assert.equal(filterByTitle(all, "  ").length, 3);
  assert.equal(filterByTitle(all, "zzz").length, 0);
});

test("titles are escaped before they reach HTML", () => {
  assert.equal(
    escapeHtml('<img src=x onerror="a">&\''),
    "&lt;img src=x onerror=&quot;a&quot;&gt;&amp;&#39;",
  );
});
