// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { SessionSummary } from "@srctool/farmhand-protocol";
import { SessionsController } from "./controller.js";
import { render } from "./render.js";
import { groupFamilies } from "./tree.js";

const NOW = new Date(2026, 11, 19, 15).getTime();
const at = (daysAgo: number, hour = 10) => new Date(2026, 11, 19 - daysAgo, hour).toISOString();
const s = (
  id: string,
  title: string,
  last: string,
  extra: Partial<SessionSummary> = {},
): SessionSummary => ({
  id,
  title,
  pinned: false,
  lastActivity: last,
  state: "idle",
  ...extra,
});
const ids = (g: ReturnType<typeof groupFamilies>) =>
  g.map((x) => [x.label, x.rows.map((r) => `${r.depth}:${r.session.id}`)]);

const FAMILY = [
  s("p", "Parent", at(2)),
  s("c1", "Child one", at(2, 11), { parentId: "p" }),
  s("c2", "Child two", at(2, 12), { parentId: "p" }),
  s("g", "Grandchild", at(2, 13), { parentId: "c1" }),
  s("solo", "Alone", at(0)),
];

test("FR-34 children are grouped under their parent, newest first, to any depth", () => {
  const groups = groupFamilies(FAMILY, "", new Set(), NOW);
  assert.deepEqual(
    ids(groups).map(([, rows]) => rows),
    [["0:solo"], ["0:p", "1:c2", "1:c1", "2:g"]],
  );
});

test("FR-34 a family sits on the day of its newest member, so active work stays visible", () => {
  const groups = groupFamilies(
    [s("p", "Old parent", at(10)), s("c", "New child", at(0), { parentId: "p" })],
    "",
    new Set(),
    NOW,
  );
  assert.deepEqual(ids(groups), [["Today", ["0:p", "1:c"]]]);
});

test("FR-34 a child whose parent is missing, or that points at itself or loops, stays on the list", () => {
  const list = [
    s("orphan", "Orphan", at(0), { parentId: "gone" }),
    s("self", "Self", at(0, 9), { parentId: "self" }),
    s("a", "A", at(0, 8), { parentId: "b" }),
    s("b", "B", at(0, 7), { parentId: "a" }),
  ];
  const shown = groupFamilies(list, "", new Set(), NOW).flatMap((g) =>
    g.rows.map((r) => r.session.id),
  );
  assert.deepEqual([...shown].sort(), ["a", "b", "orphan", "self"]);
});

test("FR-34 a pinned parent keeps its children with it in the Pinned group", () => {
  const list = [
    s("p", "P", at(5), { pinned: true }),
    s("c", "C", at(5, 11), { parentId: "p" }),
    s("x", "X", at(0)),
  ];
  assert.deepEqual(ids(groupFamilies(list, "", new Set(), NOW)), [
    ["Pinned", ["0:p", "1:c"]],
    ["Today", ["0:x"]],
  ]);
});

test("FR-34 collapsing a parent hides its children but still counts them", () => {
  const rows = groupFamilies(FAMILY, "", new Set(["p"]), NOW).flatMap((g) => g.rows);
  const p = rows.find((r) => r.session.id === "p");
  assert.equal(p?.collapsed, true);
  assert.equal(p?.descendants, 3);
  assert.ok(!rows.some((r) => r.session.id === "c1"));
});

test("FR-11 a search that matches a child also shows its parents; one that matches a parent shows its children", () => {
  const byChild = groupFamilies(FAMILY, "grandchild", new Set(), NOW).flatMap((g) =>
    g.rows.map((r) => r.session.id),
  );
  assert.deepEqual(byChild, ["p", "c1", "g"]);
  const byParent = groupFamilies(FAMILY, "parent", new Set(["p"]), NOW).flatMap((g) =>
    g.rows.map((r) => r.session.id),
  );
  assert.deepEqual(byParent, ["p", "c2", "c1", "g"], "a search opens collapsed families");
  assert.deepEqual(groupFamilies(FAMILY, "zzz", new Set(), NOW), []);
});

test("FR-34 the list shows parent and child: the child row is indented and the parent has a fold button", async () => {
  const host = {
    async call<T>(method: string): Promise<T> {
      if (method === "farmhand.profiles.list") return { profiles: [], current: "personal" } as T;
      return { sessions: FAMILY, cursor: null } as T;
    },
  };
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  let html = render(c.state, NOW);
  assert.match(html, /data-id="c1" data-depth="1"[^>]*padding-left:16px/);
  assert.match(html, /data-id="g" data-depth="2"[^>]*padding-left:32px/);
  assert.match(
    html,
    /class="fold" data-action="toggle-children" data-id="p" aria-expanded="true"[^>]*>▾ 3/,
  );
  c.toggleChildren("p");
  html = render(c.state, NOW);
  assert.doesNotMatch(html, /data-id="c1"/);
  assert.match(html, /aria-expanded="false"[^>]*>▸ 3/);
});
