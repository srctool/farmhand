// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  applyTheme,
  hostFrom,
  type Peer,
  pathOfUri,
  projectRoot,
  subscribe,
  TOPIC_PREFIX,
  topicOf,
} from "./croft.js";

function peer(answer: (method: string, params: unknown) => unknown = () => null) {
  const calls: { method: string; params: unknown }[] = [];
  const handlers = new Map<string, (p: unknown) => void>();
  const p: Peer = {
    request: async (method, params) => {
      calls.push({ method, params });
      return answer(method, params);
    },
    onNotification: (method, h) => {
      handlers.set(method, h);
    },
  };
  return { p, calls, send: (method: string, params: unknown) => handlers.get(method)?.(params) };
}

test("FR-3 a view's call reaches the sidecar through sidecar.call", async () => {
  const { p, calls } = peer(() => ({ chatId: "c1" }));
  const got = await hostFrom(p).call<{ chatId: string }>("farmhand.chat.start", { root: "/r" });
  assert.deepEqual(got, { chatId: "c1" });
  assert.deepEqual(calls, [
    { method: "sidecar.call", params: { method: "farmhand.chat.start", params: { root: "/r" } } },
  ]);
});

test("FR-3 a call with no parameters sends an empty object, not a missing field", async () => {
  const { p, calls } = peer();
  await hostFrom(p).call("farmhand.sessions.list");
  const sent = calls[0]?.params as { params: unknown } | undefined;
  assert.deepEqual(sent?.params, {});
});

test("FR-3 an error from the host reaches the caller unchanged", async () => {
  const boom = { code: -32004, message: "no sidecar" };
  const p: Peer = { request: () => Promise.reject(boom), onNotification: () => undefined };
  await assert.rejects(hostFrom(p).call("x"), (e) => e === boom);
});

test("FR-3 an event is passed on for the topics asked for, and for no other", async () => {
  const { p, calls, send } = peer();
  const seen: [string, unknown][] = [];
  await subscribe(p, ["chat.event", "chat.state"], (n, payload) => seen.push([n, payload]));
  assert.deepEqual(
    calls.map((c) => c.params),
    [{ topic: `${TOPIC_PREFIX}chat.event` }, { topic: `${TOPIC_PREFIX}chat.state` }],
  );
  send("events.event", { topic: topicOf("chat.event"), payload: { n: 1 } });
  send("events.event", { topic: topicOf("helper.status"), payload: { n: 2 } });
  send("events.event", { topic: "theme.changed", payload: { n: 3 } });
  send("events.event", null);
  assert.deepEqual(seen, [["chat.event", { n: 1 }]]);
});

test("FR-3 a subscribe the host refuses is not fatal", async () => {
  const p: Peer = {
    request: () => Promise.reject(new Error("no")),
    onNotification: () => undefined,
  };
  await subscribe(p, ["chat.event"], () => undefined);
});

test("the topic prefix is the one the sidecar publishes with today", () => {
  assert.equal(TOPIC_PREFIX, "srctool.farmhand.");
  assert.equal(topicOf("chat.event"), "srctool.farmhand.chat.event");
});

test("FR-3 a file URI becomes the path the sidecar runs claude in", () => {
  assert.equal(pathOfUri("file:///Users/a/My%20Project/"), "/Users/a/My Project");
  assert.equal(pathOfUri("file:///"), "/");
  assert.equal(pathOfUri("/already/a/path/"), "/already/a/path");
});

test("FR-3 the project root is the first root of the active project", async () => {
  const { p, calls } = peer((m) =>
    m === "projects.active"
      ? { project: { id: "p1" } }
      : { roots: ["file:///w/app/", "file:///w/x/"] },
  );
  assert.equal(await projectRoot(p), "/w/app");
  assert.deepEqual(calls[1], { method: "projects.roots", params: { projectId: "p1" } });
});

test("FR-3 no open project gives no root", async () => {
  const { p } = peer(() => ({ project: null }));
  assert.equal(await projectRoot(p), null);
});

test("the host's theme tokens become CSS variables", () => {
  const set: [string, string][] = [];
  applyTheme({ setProperty: (n, v) => set.push([n, v]) }, { "--a": "1", "--b": "2" });
  applyTheme({ setProperty: () => assert.fail("nothing to set") }, undefined);
  assert.deepEqual(set, [
    ["--a", "1"],
    ["--b", "2"],
  ]);
});
