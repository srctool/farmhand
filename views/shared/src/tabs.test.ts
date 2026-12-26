// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  emptyTabs,
  keepAlive,
  MAX_DRAFT,
  MAX_TABS,
  restore,
  STATE_VERSION,
  snapshot,
  Tabs,
} from "./tabs.js";

const tab = (id: string | null, extra = {}) => ({
  sessionId: id,
  profileId: "personal",
  root: "/p",
  title: `Chat ${id}`,
  draft: "",
  scroll: 0,
  ...extra,
});

test("FR-27 open tabs, drafts and scroll positions survive a freeze and restore", () => {
  const a = new Tabs();
  a.open(tab("s1"));
  a.open(tab("s2"));
  a.setDraft(0, "half-written thought");
  a.setScroll(1, 1234.6);
  a.activate(1);
  const saved = JSON.parse(JSON.stringify(a.snapshot()));
  const b = new Tabs();
  b.load(saved);
  assert.deepEqual(b.state, {
    tabs: [tab("s1", { draft: "half-written thought" }), tab("s2", { scroll: 1235 })],
    active: 1,
  });
});

test("FR-27 the snapshot holds ids, titles and the user's own text, nothing from the transcript", () => {
  const s = snapshot({ tabs: [tab("s1", { draft: "d" })], active: 0 }) as {
    tabs: Array<Record<string, unknown>>;
  };
  assert.deepEqual(Object.keys(s.tabs[0] ?? {}).sort(), [
    "draft",
    "profileId",
    "root",
    "scroll",
    "sessionId",
    "title",
  ]);
});

test("FR-27 a tab for a session that no longer exists is dropped and the active tab follows", () => {
  const saved = snapshot({ tabs: [tab("gone"), tab("here"), tab("also")], active: 1 });
  const r = restore(saved, { exists: (id) => id !== "gone" });
  assert.deepEqual(
    r.tabs.map((t) => t.sessionId),
    ["here", "also"],
  );
  assert.equal(r.active, 0);
});

test("FR-27 a chat never started keeps its draft; an empty one is not kept", () => {
  const saved = snapshot({ tabs: [tab(null, { draft: "idea" }), tab(null)], active: 0 });
  const r = restore(saved);
  assert.equal(r.tabs.length, 1);
  assert.equal(r.tabs[0]?.draft, "idea");
});

test("FR-27 a broken, foreign or future snapshot opens an empty Farmhand instead of failing", () => {
  for (const bad of [
    null,
    undefined,
    5,
    "x",
    [],
    {},
    { version: 99, tabs: [] },
    { version: STATE_VERSION },
    { version: STATE_VERSION, tabs: "no" },
  ]) {
    assert.deepEqual(restore(bad), emptyTabs());
  }
});

test("FR-27 bad entries are skipped and good ones kept", () => {
  const r = restore({
    version: STATE_VERSION,
    active: 2,
    tabs: [
      null,
      7,
      { profileId: "p" },
      { sessionId: "ok", profileId: "p", root: "/r", scroll: "x", draft: 5 },
      { sessionId: "ok2", profileId: "p", root: "/r", scroll: -4 },
    ],
  });
  assert.deepEqual(
    r.tabs.map((t) => [t.sessionId, t.scroll, t.draft]),
    [
      ["ok", 0, ""],
      ["ok2", 0, ""],
    ],
  );
  assert.equal(r.active, 0, "an active index that was dropped falls back to the first tab");
});

test("FR-27 the same session is never restored twice and the number of tabs is bounded", () => {
  const dup = restore({ version: STATE_VERSION, active: 0, tabs: [tab("s"), tab("s")] });
  assert.equal(dup.tabs.length, 1);
  const many = restore({
    version: STATE_VERSION,
    active: 0,
    tabs: Array.from({ length: 80 }, (_, i) => tab(`s${i}`)),
  });
  assert.equal(many.tabs.length, MAX_TABS);
});

test("FR-27 a very long draft is cut, not lost", () => {
  const r = restore(
    snapshot({ tabs: [tab("s", { draft: "x".repeat(MAX_DRAFT + 500) })], active: 0 }),
  );
  assert.equal(r.tabs[0]?.draft.length, MAX_DRAFT);
});

test("opening a session that is already open focuses its tab", () => {
  const t = new Tabs();
  t.open(tab("s1"));
  t.open(tab("s2"));
  t.open(tab("s1"));
  assert.equal(t.state.tabs.length, 2);
  assert.equal(t.state.active, 0);
  t.open(tab("s1", { profileId: "work" }));
  assert.equal(t.state.tabs.length, 3, "the same id in another profile is another chat");
});

test("closing tabs keeps the active one pointing at the right chat", () => {
  const t = new Tabs();
  for (const id of ["a", "b", "c"]) t.open(tab(id));
  t.activate(2);
  t.close(0);
  assert.equal(t.state.tabs[t.state.active]?.sessionId, "c");
  t.close(1);
  assert.equal(t.state.tabs[t.state.active]?.sessionId, "b");
  t.close(0);
  assert.deepEqual(t.state, emptyTabs());
});

test("a first message gives a new chat its session so it survives a freeze", () => {
  const t = new Tabs();
  t.open(tab(null, { draft: "go" }));
  t.attachSession(0, "s9", "Fix the build");
  t.setDraft(0, "");
  const r = restore(t.snapshot());
  assert.equal(r.tabs[0]?.sessionId, "s9");
  assert.equal(r.tabs[0]?.title, "Fix the build");
});

test("FR-27 Farmhand stays live while any chat is running, starting or waiting for the user", () => {
  assert.equal(keepAlive(["idle", "idle"]), false);
  assert.equal(keepAlive([]), false);
  for (const s of ["starting", "running", "waiting"]) assert.equal(keepAlive(["idle", s]), true);
  assert.equal(keepAlive(["exited"]), false);
});
