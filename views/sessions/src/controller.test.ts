// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { ArchivedSession, Host, SessionSummary } from "@srctool/farmhand-protocol";
import { SessionsController } from "./controller.js";
import { render } from "./render.js";

const NOW = new Date(2026, 11, 19, 15).getTime();
const iso = (daysAgo: number) => new Date(2026, 11, 19 - daysAgo, 10).toISOString();
const sess = (
  id: string,
  title: string,
  daysAgo: number,
  extra: Partial<SessionSummary> = {},
): SessionSummary => ({
  id,
  title,
  pinned: false,
  lastActivity: iso(daysAgo),
  state: "idle",
  ...extra,
});

const PROFILES = {
  profiles: [
    {
      id: "personal",
      name: "Personal",
      icon: "🌱",
      folder: null,
      signedIn: true,
      account: "a",
      notify: true,
      badge: true,
    },
    {
      id: "work",
      name: "Work",
      icon: "💼",
      folder: "/w",
      signedIn: true,
      account: "b",
      notify: true,
      badge: true,
    },
  ],
  current: "personal",
};

/** A sample store on a fake host: sessions per profile; every call is recorded. */
function fakeHost(sessions: Record<string, SessionSummary[]>, fail: Set<string> = new Set()) {
  const calls: Array<[string, unknown]> = [];
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (fail.has(method)) throw new Error("boom");
      if (method === "farmhand.profiles.list") return PROFILES as T;
      if (method === "farmhand.sessions.list") {
        const p = params as { profileId: string };
        return { sessions: sessions[p.profileId] ?? [], cursor: null } as T;
      }
      return {} as T;
    },
  };
  return { host, calls };
}

const STORE = {
  personal: [
    sess("a", "Add a README", 0),
    sess("b", "Fix the build", 1, { pinned: true }),
    sess("c", "Plan <b>x</b>", 3, { state: "running" }),
  ],
  work: [sess("w1", "Quarterly report", 0, { state: "waiting" })],
};

test("FR-9 the list renders from a sample store on the fake host, grouped by day", async () => {
  const { host } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  const html = render(c.state, NOW);
  assert.match(html, /<h3>Pinned<\/h3>.*Fix the build/s);
  assert.match(html, /<h3>Today<\/h3>.*Add a README/s);
  assert.ok(html.indexOf("Pinned") < html.indexOf("Today"));
  assert.match(html, /Personal/);
});

test("FR-9 each row shows its state: running and waiting have a chip, idle none", async () => {
  const { host } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  const html = render(c.state, NOW);
  assert.match(
    html,
    /data-state="running"[^>]*>(?:<span[^>]*>.*?<\/span>)?<span class="title">Plan[\s\S]*?Running/,
  );
  assert.equal(html.match(/class="chip"/g)?.length, 1);
});

test("FR-9 titles are escaped, so a title cannot inject markup", async () => {
  const { host } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  const html = render(c.state, NOW);
  assert.ok(!html.includes("<b>x</b>"));
  assert.ok(html.includes("Plan &lt;b&gt;x&lt;/b&gt;"));
});

test("FR-11 typing in the search box narrows the list to matching titles", async () => {
  const { host } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  c.setQuery("build");
  assert.deepEqual(
    c.visible().map((s) => s.id),
    ["b"],
  );
  assert.match(render(c.state, NOW), /Fix the build/);
  assert.doesNotMatch(render(c.state, NOW), /Add a README/);
  c.setQuery("zzz");
  assert.match(render(c.state, NOW), /No chats match/);
});

test("FR-20 switching profile asks the sidecar and shows that profile's sessions", async () => {
  const { host, calls } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  await c.switchProfile("work");
  assert.deepEqual(calls.find(([m]) => m === "farmhand.profiles.switch")?.[1], { id: "work" });
  assert.deepEqual(
    c.state.sessions.map((s) => s.id),
    ["w1"],
  );
  assert.match(render(c.state, NOW), /Work/);
  assert.match(render(c.state, NOW), /Waiting for you/);
});

test("FR-10 rename and pin call the sidecar and update the row at once", async () => {
  const { host, calls } = fakeHost(STORE);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  await c.rename("a", "  Docs  ");
  await c.pin("a", true);
  assert.deepEqual(calls.find(([m]) => m === "farmhand.sessions.rename")?.[1], {
    id: "a",
    title: "Docs",
  });
  assert.deepEqual(calls.find(([m]) => m === "farmhand.sessions.pin")?.[1], {
    id: "a",
    pinned: true,
  });
  const a = c.state.sessions.find((s) => s.id === "a");
  assert.equal(a?.title, "Docs");
  assert.equal(a?.pinned, true);
  const before = calls.length;
  await c.rename("a", "   ");
  assert.equal(calls.length, before, "an empty title is not sent");
});

test("F2 loading shows skeleton rows, empty shows New chat, error shows Retry", async () => {
  const { host } = fakeHost({ personal: [] });
  const c = new SessionsController({ host, root: "/p" });
  const pending = c.load();
  assert.match(render(c.state, NOW), /skeleton-row/);
  await pending;
  assert.match(render(c.state, NOW), /No chats in this project yet\.[\s\S]*New chat/);

  const broken = fakeHost({}, new Set(["farmhand.sessions.list"]));
  const b = new SessionsController({ host: broken.host, root: "/p" });
  await b.load();
  assert.equal(b.state.status, "error");
  assert.match(render(b.state, NOW), /Couldn't read chats for Personal\.[\s\S]*Retry/);
});

test("F2 a retry after an error loads the list", async () => {
  const failing = new Set(["farmhand.sessions.list"]);
  const { host } = fakeHost(STORE, failing);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  assert.equal(c.state.status, "error");
  failing.clear();
  await c.load();
  assert.equal(c.state.status, "ready");
  assert.equal(c.state.sessions.length, 3);
});

test("a store change refreshes the list quietly and a failed refresh keeps what is shown", async () => {
  const failing = new Set<string>();
  const data: Record<string, SessionSummary[]> = { personal: [sess("a", "One", 0)] };
  const { host } = fakeHost(data, failing);
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  data.personal = [sess("a", "One", 0), sess("n", "New one", 0)];
  await c.onChanged();
  assert.equal(c.state.sessions.length, 2);
  failing.add("farmhand.sessions.list");
  await c.onChanged();
  assert.equal(c.state.status, "ready");
  assert.equal(c.state.sessions.length, 2);
});

test("an older, slower load never overwrites a newer one", async () => {
  let release: () => void = () => {};
  const gate = new Promise<void>((r) => {
    release = r;
  });
  let first = true;
  const host: Host = {
    async call<T>(method: string): Promise<T> {
      if (method === "farmhand.profiles.list") return PROFILES as T;
      if (first) {
        first = false;
        await gate;
        return { sessions: [sess("old", "Old", 0)], cursor: null } as T;
      }
      return { sessions: [sess("new", "New", 0)], cursor: null } as T;
    },
  };
  const c = new SessionsController({ host, root: "/p" });
  const slow = c.load();
  await Promise.resolve();
  const fast = c.load();
  await fast;
  release();
  await slow;
  assert.deepEqual(
    c.state.sessions.map((s) => s.id),
    ["new"],
  );
});

const ARCHIVED: ArchivedSession[] = [
  {
    id: "o1",
    profileId: "work",
    profileName: "Work",
    title: "Old <i>invoice</i> export",
    folder: "/clients/shop",
    lastActivity: null,
    source: "farmhand",
  },
  {
    id: "o2",
    profileId: "personal",
    profileName: "Personal",
    title: "Docs from desktop",
    folder: "/work/app",
    lastActivity: null,
    source: "desktop",
  },
];

function archivedHost() {
  const base = fakeHost(STORE);
  const seen: unknown[] = [];
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.sessions.archived") {
        seen.push(params);
        const q = ((params as { query?: string }).query ?? "").toLowerCase();
        return {
          sessions: ARCHIVED.filter((a) => !q || a.title.toLowerCase().includes(q)),
        } as T;
      }
      return base.host.call<T>(method, params);
    },
  };
  return { host, calls: base.calls, seen };
}

test("FR-36 the Archived section is closed until opened, then lists every profile's archived chats", async () => {
  const { host } = archivedHost();
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  let html = render(c.state, NOW);
  assert.match(html, /aria-expanded="false">▸ Archived/);
  assert.doesNotMatch(html, /Old/);
  await c.toggleArchived();
  html = render(c.state, NOW);
  assert.match(html, /Old &lt;i&gt;invoice&lt;\/i&gt; export/, "titles are escaped");
  assert.match(html, /chip">Work</);
  assert.match(html, /chip">Personal</);
  assert.match(html, /title="\/clients\/shop">shop</);
});

test("FR-36 a chat archived in Farmhand can be brought back; one from Claude desktop only says where", async () => {
  const { host } = archivedHost();
  const c = new SessionsController({ host, root: "/p" });
  await c.toggleArchived();
  const html = render(c.state, NOW);
  assert.equal((html.match(/data-action="unarchive"/g) ?? []).length, 1);
  assert.match(html, /data-id="o1" data-profile="work"/);
  assert.match(html, /Claude desktop/);
});

test("FR-36 searching asks the sidecar, and an empty result and a failure have their own text", async () => {
  const { host, seen } = archivedHost();
  const c = new SessionsController({ host, root: "/p" });
  await c.toggleArchived();
  await c.searchArchived("invoice");
  assert.deepEqual(seen.at(-1), { query: "invoice" });
  assert.equal(c.state.archived.rows.length, 1);
  await c.searchArchived("zzz");
  assert.match(render(c.state, NOW), /No archived chats match “zzz”/);
  const failing = fakeHost(STORE, new Set(["farmhand.sessions.archived"]));
  const f = new SessionsController({ host: failing.host, root: "/p" });
  await f.toggleArchived();
  assert.match(render(f.state, NOW), /Couldn't read archived chats/);
});

test("FR-36 archiving asks the sidecar, then reloads the list, and the section when it is open", async () => {
  const { host, calls } = archivedHost();
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  await c.toggleArchived();
  calls.length = 0;
  await c.archive("a", true);
  const order = calls.map(([m]) => m);
  assert.deepEqual(calls[0], ["farmhand.sessions.archive", { id: "a", archived: true }]);
  assert.ok(order.indexOf("farmhand.sessions.list") > 0, "the list is reloaded after");
  assert.equal(
    c.state.sessions.some((s) => s.id === "a"),
    true,
    "the sidecar decides what the list holds",
  );
});

test("FR-11 titles filter at once and the text of the chats is asked after, then both are shown", async () => {
  const asked: unknown[] = [];
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.profiles.list") return PROFILES as T;
      const p = params as { query?: string };
      if (method === "farmhand.sessions.list") {
        if (p.query) {
          asked.push(params);
          // The sidecar found "b" by its text (the title does not hold the word).
          return { sessions: [sess("b", "Fix the build", 1)], cursor: null, partial: true } as T;
        }
        return { sessions: STORE.personal, cursor: null } as T;
      }
      return {} as T;
    },
  };
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  c.setQuery("readme");
  assert.deepEqual(
    c.visible().map((s) => s.id),
    ["a"],
    "the title filters at once",
  );
  const pending = c.searchText();
  assert.match(render(c.state, NOW), /Searching the text of chats/);
  await pending;
  assert.deepEqual(asked, [{ root: "/p", profileId: "personal", query: "readme" }]);
  assert.deepEqual(
    c.visible().map((s) => s.id),
    ["a", "b"],
    "the text match is added to the title match",
  );
  const html = render(c.state, NOW);
  assert.match(html, /Add a README/);
  assert.match(html, /Fix the build/);
  assert.match(html, /Older chats were checked by title only/);
});

test("FR-11 an answer for an older search is dropped and a failed text search keeps the titles", async () => {
  let release: (v: unknown) => void = () => {};
  const slow = new Promise((r) => {
    release = r;
  });
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.profiles.list") return PROFILES as T;
      const p = params as { query?: string };
      if (method === "farmhand.sessions.list" && p.query === "old") return (await slow) as T;
      if (method === "farmhand.sessions.list" && p.query === "boom") throw new Error("no");
      return { sessions: STORE.personal, cursor: null } as T;
    },
  };
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  c.setQuery("old");
  const first = c.searchText();
  c.setQuery("build");
  await c.searchText();
  release({ sessions: [sess("a", "Add a README", 0)], cursor: null });
  await first;
  assert.equal(c.state.text.query, "build");
  assert.equal(c.state.text.ids.size, 3, 'the slow answer for "old" did not overwrite it');
  c.setQuery("boom");
  await c.searchText();
  assert.equal(c.state.text.pending, false);
  assert.equal(c.state.text.ids.size, 0);
  c.setQuery("");
  await c.searchText();
  assert.equal(render(c.state, NOW).includes("Searching"), false);
});

test("FR-14 a chat state event marks the rows that run or wait, and clears the ones that finished", async () => {
  const data: Record<string, SessionSummary[]> = {
    personal: [sess("a", "One", 0), sess("b", "Two", 1, { state: "running" })],
  };
  let live: Array<{ sessionId: string; state: string }> = [
    { sessionId: "a", state: "waiting" },
    { sessionId: "b", state: "running" },
  ];
  const base = fakeHost(data);
  const host: Host = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.chat.running") return { chats: live, waiting: 1 } as T;
      return base.host.call<T>(method, params);
    },
  };
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  await c.onChatState();
  const html = render(c.state, NOW);
  assert.match(html, /data-id="a"[^>]*data-state="waiting"/);
  assert.match(html, /data-id="b"[^>]*data-state="running"/);
  live = [];
  await c.onChatState();
  assert.deepEqual(
    c.state.sessions.map((s) => s.state),
    ["idle", "idle"],
  );
});

test("AC-13 a profile that signs out gets the Signed out badge, only that one, and it clears on sign-in", async () => {
  const { host } = fakeHost({ personal: [], work: [] });
  const c = new SessionsController({ host, root: "/p" });
  await c.load();
  assert.doesNotMatch(render(c.state, NOW), /Signed out/);
  c.onProfileStatus({ profileId: "work", signedIn: false });
  assert.equal(c.state.profiles.find((p) => p.id === "personal")?.signedIn, true);
  assert.doesNotMatch(render(c.state, NOW), /Signed out/, "Personal is shown: no badge");
  await c.switchProfile("work");
  c.onProfileStatus({ profileId: "work", signedIn: false });
  assert.match(render(c.state, NOW), /data-badge="signed-out">Signed out/);
  c.onProfileStatus({ profileId: "work", signedIn: true });
  assert.doesNotMatch(render(c.state, NOW), /Signed out/);
  c.onProfileStatus({ profileId: "work", signedIn: false, signInFailed: true });
  assert.equal(
    c.state.profiles.find((p) => p.id === "work")?.signedIn,
    true,
    "a failed sign-in is not a change",
  );
});
