// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { COMMANDS, isCommandId } from "./commands.js";

const manifest = readFileSync(new URL("../../sprout.toml", import.meta.url), "utf8");

/** The `[[contributes.<table>]]` blocks of the manifest as key/value maps (flat strings only). */
function blocks(table: string): Record<string, string>[] {
  return manifest
    .split(/^\[\[/m)
    .filter((b) => b.startsWith(`contributes.${table}]]`))
    .map((b) =>
      Object.fromEntries(
        [...b.matchAll(/^(\w+)\s*=\s*"([^"]*)"/gm)].map((m) => [m[1] as string, m[2] as string]),
      ),
    );
}

test("FR-24 the commands in the code are the commands in sprout.toml", () => {
  const declared = blocks("commands");
  assert.deepEqual(
    declared.map((c) => ({
      id: c["id"],
      title: c["title"],
      keybinding: c["keybinding"] ?? null,
      part: c["part"],
    })),
    COMMANDS.map((c) => ({ ...c })),
  );
});

test("FR-24 every command and the profile switcher is in a menu, with the UI spec's keys", () => {
  const menus = blocks("menus");
  // "Focus the Prompt" is a key only: the UI spec's menu does not list it.
  for (const c of COMMANDS.filter((c) => c.id !== "farmhand.focusPrompt")) {
    assert.ok(
      menus.some((m) => m["command"] === c.id),
      `${c.id} has a menu item`,
    );
  }
  assert.ok(menus.some((m) => m["switcher"] === "profile"));
  const switcher = blocks("switchers")[0];
  assert.equal(switcher?.["id"], "profile");
  assert.equal(switcher?.["keybinding"], "mod+alt+P", "⌥⌘P: Switch profile…");
  const key = (id: string) => COMMANDS.find((c) => c.id === id)?.keybinding;
  assert.equal(key("farmhand.newChat"), "mod+n");
  assert.equal(key("farmhand.stop"), "mod+.");
  assert.equal(key("farmhand.focusPrompt"), "mod+l");
  assert.equal(key("farmhand.toggleSessionPanel"), "mod+shift+i");
  assert.equal(key("farmhand.findInChat"), "mod+f");
});

test("FR-24 only Farmhand's own command ids are accepted", () => {
  assert.equal(isCommandId("farmhand.stop"), true);
  assert.equal(isCommandId("graft.commit"), false);
  assert.equal(isCommandId(undefined), false);
});
