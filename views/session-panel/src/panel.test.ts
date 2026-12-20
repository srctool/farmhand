// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { Host } from "@srctool/farmhand-protocol";
import { PanelController } from "./controller.js";
import { barPercent, render } from "./render.js";

type Handler = (params: Record<string, unknown>) => unknown;

function fake(handlers: Record<string, Handler>): { host: Host; calls: [string, unknown][] } {
  const calls: [string, unknown][] = [];
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      const h = handlers[method];
      if (!h) throw new Error(`no handler for ${method}`);
      return h((params ?? {}) as Record<string, unknown>) as T;
    },
  };
  return { host, calls };
}

const base: Record<string, Handler> = {
  "farmhand.chat.folders": () => ({ root: "/work/demo", added: ["/work/lib"] }),
  "farmhand.chat.context": () => ({ usedTokens: 40000, windowTokens: 200000, percent: 20 }),
  "farmhand.chat.connectors": () => ({
    servers: [
      { name: "croft", status: "connected", needsSignIn: false, tools: 4 },
      { name: "docs", status: "needs-auth", needsSignIn: true, tools: 0 },
      { name: "broken", status: "failed", needsSignIn: false, tools: 0 },
    ],
  }),
};

test("FR-15 the environment shows this computer, the working folder and the added folders", async () => {
  const c = new PanelController(fake(base).host);
  await c.show("c1");
  const html = render(c.state);
  assert.match(html, /This computer/);
  assert.match(html, /\/work\/demo/);
  assert.match(html, /\/work\/lib/);
  assert.match(html, /data-action="add-folder"/);
});

test("FR-15 adding a folder shows it, and a refusal is shown under the button instead of thrown", async () => {
  const { host } = fake({
    ...base,
    "farmhand.chat.addFolder": (p) => {
      if (p.folder === "/other-profile")
        throw new Error("belongs to a project open under another profile");
      return { added: ["/work/lib", p.folder] };
    },
  });
  const c = new PanelController(host);
  await c.show("c1");
  await c.addFolder("/work/new");
  assert.match(render(c.state), /\/work\/new/);
  await c.addFolder("/other-profile");
  assert.match(render(c.state), /another profile/);
  assert.match(render(c.state), /\/work\/new/, "the folders already added stay");
});

test("FR-16 context shows the percent in a bar and Compact reloads it", async () => {
  let percent = 80;
  const { host, calls } = fake({
    ...base,
    "farmhand.chat.context": () => ({ usedTokens: percent * 2000, windowTokens: 200000, percent }),
    "farmhand.chat.compact": () => {
      percent = 10;
      return {};
    },
  });
  const c = new PanelController(host);
  await c.show("c1");
  assert.match(render(c.state), /aria-valuenow="80"/);
  assert.match(render(c.state), /80% used/);
  await c.compact();
  assert.ok(calls.some(([m]) => m === "farmhand.chat.compact"));
  assert.match(render(c.state), /aria-valuenow="10"/);
  assert.equal(c.state.compacting, false);
});

test("FR-16 before the first turn there is no percent and no Compact button", async () => {
  const c = new PanelController(
    fake({
      ...base,
      "farmhand.chat.context": () => ({ usedTokens: null, windowTokens: null, percent: null }),
    }).host,
  );
  await c.show("c1");
  const html = render(c.state);
  assert.match(html, /No turn yet/);
  assert.doesNotMatch(html, /data-action="compact"/);
});

test("FR-16 a bar never goes past 100 or below 0", () => {
  assert.equal(barPercent(131.4), 100);
  assert.equal(barPercent(-3), 0);
  assert.equal(barPercent(19.6), 20);
});

test("FR-17 connectors show their status, mark the ones needing sign-in and give a failed one Show log", async () => {
  const c = new PanelController(fake(base).host);
  await c.show("c1");
  const html = render(c.state);
  assert.match(html, /croft/);
  assert.match(html, /4 tools/);
  assert.match(html, /Needs sign-in/);
  assert.match(html, /<li class="failed">.*broken.*data-action="show-log" data-name="broken"/s);
  assert.equal((html.match(/data-action="show-log"/g) ?? []).length, 1);
});

test("F5 states: one section failing does not blank the others, and Retry reloads", async () => {
  let fail = true;
  const c = new PanelController(
    fake({
      ...base,
      "farmhand.chat.connectors": () => {
        if (fail) throw new Error("claude gave no list");
        return { servers: [] };
      },
    }).host,
  );
  await c.show("c1");
  let html = render(c.state);
  assert.match(html, /claude gave no list/);
  assert.match(html, /20% used/);
  fail = false;
  await c.refresh();
  html = render(c.state);
  assert.match(html, /No connectors/);
});

test("F5 states: no chat shows a placeholder, and a loading chat shows skeletons", async () => {
  const c = new PanelController(fake(base).host);
  assert.match(render(c.state), /Open a chat/);
  const p = c.show("c1");
  assert.match(render(c.state), /aria-busy="true"/);
  await p;
});

test("F5 an older chat's slow answer does not overwrite the newer chat's panel", async () => {
  let release: (v: unknown) => void = () => {};
  const slow = new Promise((r) => {
    release = r;
  });
  const { host } = fake({
    ...base,
    "farmhand.chat.folders": (p) => (p.chatId === "old" ? slow : { root: "/new", added: [] }),
  });
  const c = new PanelController(host);
  const first = c.show("old");
  await c.show("new");
  release({ root: "/old", added: [] });
  await first;
  assert.match(render(c.state), /\/new/);
  assert.doesNotMatch(render(c.state), /\/old/);
});
