// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const repo = (path: string) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

test("FR-26 the manifest has a workbench, so Croft puts Farmhand in the dock", () => {
  const table = /^\[workbench\]$([^[]*(?:\[[^\n]*\][^[]*)*)/m.exec(repo("sprout.toml"));
  assert.ok(
    table,
    "sprout.toml needs [workbench]: without it a sprout with companions is rail only",
  );
  assert.match(repo("sprout.toml"), /^layout = \[[^\]]*"main:chat"[^\]]*\]$/m);
});

test("F1 F2 F5 every class a view draws has a style, and the build puts it in every page", () => {
  const css = repo("views/shared/style.css");
  const sources = [
    "views/chat/src/render.ts",
    "views/chat/src/markdown.ts",
    "views/sessions/src/render.ts",
    "views/session-panel/src/render.ts",
  ];
  const classes = new Set<string>();
  for (const source of sources) {
    for (const [, list] of repo(source).matchAll(/class="([^"$]+)/g)) {
      for (const name of (list ?? "").trim().split(/\s+/)) classes.add(name);
    }
  }
  assert.ok(classes.size > 20);
  const bare = [...classes].filter((name) => !new RegExp(`\\.${name}(?![\\w-])`).test(css));
  assert.deepEqual(bare, []);
  assert.match(css, /textarea\s*\{[^}]*width:\s*100%/);
  assert.match(repo("scripts/build-views.mjs"), /style\.css/);
});
