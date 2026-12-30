// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import { type ChatEvent, type ChatHost, ErrorCodes } from "@srctool/farmhand-protocol";
import { ChatController, companionModes } from "./controller.js";
import { findMatches, step } from "./find.js";
import { renderMarkdown } from "./markdown.js";
import {
  buildMessage,
  insertMention,
  keyAction,
  matchCommands,
  mentionQuery,
  resumeCommand,
  slashQuery,
} from "./prompt.js";
import { folderName, render } from "./render.js";
import { pendingPermission, replay } from "./transcript.js";

const OPTS = {
  root: "/p",
  profileId: "personal",
  profileName: "Work",
  signInCommand: "CLAUDE_CONFIG_DIR=/w claude",
};

function fakeHost(fail: Record<string, unknown> = {}) {
  const calls: Array<[string, unknown]> = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method in fail) throw fail[method];
      if (method === "farmhand.chat.start") return { chatId: "chat-1", sessionId: "s1" } as T;
      return {} as T;
    },
  };
  return { host, calls };
}
const text = (id: string, markdown: string): ChatEvent => ({
  kind: "text",
  messageId: id,
  markdown,
});
const delta = (id: string, t: string): ChatEvent => ({ kind: "textDelta", messageId: id, text: t });

// US-1: start a chat and see Claude's reply stream in.
test("US-1 a reply streams in delta by delta, with a caret, then settles on the full text", () => {
  const start = replay([
    { kind: "user", text: "ping", attachments: [] },
    delta("m1", "po"),
    delta("m1", "ng"),
  ]);
  const html = render({ ...base(), transcript: start });
  assert.match(html, /class="bubble">ping/);
  assert.match(html, /pong[\s\S]*class="caret"/);
  const done = replay([...events(start), text("m1", "pong")]);
  assert.doesNotMatch(render({ ...base(), transcript: done }), /class="caret"/);
  assert.equal(
    done.entries.filter((e) => e.type === "assistant").length,
    1,
    "the final text replaces the deltas",
  );
});

function events(t: ReturnType<typeof replay>): ChatEvent[] {
  return t.entries.flatMap((e): ChatEvent[] =>
    e.type === "user"
      ? [{ kind: "user", text: e.text, attachments: e.attachments }]
      : e.type === "assistant"
        ? [delta(e.messageId, e.text)]
        : [],
  );
}

function base() {
  return {
    title: "Chat",
    run: "idle" as const,
    transcript: replay([]),
    blocker: null,
    exited: null,
    loading: false,
    expanded: new Set<string>(),
    showAll: new Set<string>(),
    draft: "",
    find: { open: false, query: "", current: 0 },
  };
}

// US-2: each tool call is a short row I can open.
test("US-2 a tool call is one collapsed row that opens to its input and result", () => {
  const t = replay([
    { kind: "toolUse", id: "t1", name: "Bash", input: { command: "ls" }, summary: "ls" },
    { kind: "toolResult", id: "t1", ok: true, summary: "3 files", output: "a\nb\nc" },
  ]);
  const closed = render({ ...base(), transcript: t });
  assert.match(
    closed,
    /▸ <strong>Bash<\/strong> <span class="input">ls<\/span> <span class="result">3 files/,
  );
  assert.doesNotMatch(closed, /tool-body/);
  const open = render({ ...base(), transcript: t, expanded: new Set(["t1"]) });
  assert.match(open, /▾[\s\S]*tool-body[\s\S]*&quot;command&quot;: &quot;ls&quot;[\s\S]*a\nb\nc/);
});

test("US-2 long output is cut with Show all, and Show all reveals it", () => {
  const long = "x".repeat(5000);
  const t = replay([
    { kind: "toolUse", id: "t1", name: "Bash", input: {}, summary: "big" },
    { kind: "toolResult", id: "t1", ok: true, summary: "", output: long },
  ]);
  const cut = render({ ...base(), transcript: t, expanded: new Set(["t1"]) });
  assert.match(cut, /Show all/);
  assert.ok(cut.length < 4000);
  assert.ok(
    render({
      ...base(),
      transcript: t,
      expanded: new Set(["t1"]),
      showAll: new Set(["t1"]),
    }).includes(long),
  );
});

test("FR-4 a tool still running says so, a failed one is marked", () => {
  const running = replay([
    { kind: "toolUse", id: "t1", name: "Bash", input: {}, summary: "sleep" },
  ]);
  assert.match(render({ ...base(), transcript: running }), /data-status="running"/);
  const failed = replay([
    { kind: "toolUse", id: "t1", name: "Bash", input: {}, summary: "x" },
    { kind: "toolResult", id: "t1", ok: false, summary: "exit 1", output: "" },
  ]);
  assert.match(render({ ...base(), transcript: failed }), /data-status="failed"/);
});

test("FR-5 plans and tasks are checklists, done items struck through, one living row each", () => {
  const t = replay([
    { kind: "tasks", items: [{ text: "one", done: false }] },
    {
      kind: "tasks",
      items: [
        { text: "one", done: true },
        { text: "two", done: false },
      ],
    },
  ]);
  assert.equal(t.entries.length, 1);
  const html = render({ ...base(), transcript: t });
  assert.match(html, /<li class="done"><s>one<\/s><\/li><li class="">two<\/li>/);
});

test("FR-23 a run through Tend is marked as in Tend, under the name Claude Code gives the tool", () => {
  const t = replay([
    { kind: "toolUse", id: "t9", name: "mcp__croft__tend_run", input: {}, summary: "pnpm dev" },
  ]);
  const html = render({ ...base(), transcript: t });
  assert.match(html, /<span class="chip">In Tend<\/span>/);
  assert.doesNotMatch(html, /open-tend/, "Croft has no way to focus Tend's terminal");
});

// US-3 / FR-6: permission card.
test("FR-6 the permission card shows the tool and command with Allow once as the primary button", () => {
  const t = replay([
    { kind: "permission", requestId: "perm-1", tool: "Bash", input: {}, summary: "rm -rf build" },
  ]);
  const html = render({ ...base(), transcript: t });
  assert.match(html, /<strong>Bash<\/strong> <code>rm -rf build<\/code>/);
  assert.match(
    html,
    /class="primary" data-action="allow-once">Allow once[\s\S]*Allow for this chat[\s\S]*Deny/,
  );
});

test("FR-6 answering sends the answer for the open request and closes the card", async () => {
  const { host, calls } = fakeHost();
  const c = new ChatController({ ...OPTS, host });
  c.state = { ...c.state, draft: "go" };
  await c.send();
  c.onEvent({ kind: "permission", requestId: "perm-7", tool: "Bash", input: {}, summary: "ls" });
  await c.answer("allowChat");
  const call = calls.find(([m]) => m === "farmhand.chat.permission");
  assert.deepEqual(call?.[1], { chatId: "chat-1", requestId: "perm-7", answer: "allowChat" });
  assert.equal(pendingPermission(c.state.transcript), null);
  assert.match(render(c.state), /Bash: answered/);
  const before = calls.length;
  await c.answer("deny");
  assert.equal(calls.length, before, "nothing is open any more");
});

// FR-12: prompt box.
test("FR-12 Enter sends, Shift+Enter makes a line, composing Enter does neither", () => {
  assert.equal(keyAction("Enter", false, false), "send");
  assert.equal(keyAction("Enter", true, false), "newline");
  assert.equal(keyAction("Enter", false, true), "none");
  assert.equal(keyAction("a", false, false), "none");
});

test("FR-12 @ opens a file mention at the caret and picking one replaces it", () => {
  assert.equal(mentionQuery("look at @src/ma", 15), "src/ma");
  assert.equal(mentionQuery("mail me@home", 12), null, "an @ inside a word is not a mention");
  assert.equal(mentionQuery("@", 1), "");
  assert.deepEqual(insertMention("look at @sr and more", 11, "src/main.rs"), {
    text: "look at @src/main.rs  and more",
    caret: 21,
  });
});

test("FR-12 only picked paths become mentions, an empty draft sends nothing", () => {
  const known = new Set(["src/main.rs"]);
  assert.deepEqual(buildMessage("  fix @src/main.rs and @/etc/passwd ", known), {
    text: "fix @src/main.rs and @/etc/passwd",
    attachments: [],
    mentions: ["src/main.rs"],
  });
  assert.equal(buildMessage("   ", known), null);
});

test("US-1 the first message starts the chat, the next continues it, Send is disabled when empty", async () => {
  const { host, calls } = fakeHost();
  const c = new ChatController({ ...OPTS, host });
  assert.match(render(c.state), /data-action="send" class="primary" disabled/);
  c.setDraft("hello");
  await c.send();
  c.setDraft("more");
  await c.send();
  assert.deepEqual(
    calls.map(([m]) => m),
    ["farmhand.chat.start", "farmhand.chat.send"],
  );
  assert.deepEqual(calls[1]?.[1], {
    chatId: "chat-1",
    message: { text: "more", attachments: [], mentions: [] },
  });
  assert.equal(c.state.draft, "");
});

test("FR-7 while running Stop replaces Send and stop calls the sidecar", async () => {
  const { host, calls } = fakeHost();
  const c = new ChatController({ ...OPTS, host });
  c.setDraft("go");
  await c.send();
  c.onState({ chatId: "chat-1", state: "running" });
  assert.match(render(c.state), /data-action="stop"/);
  assert.doesNotMatch(render(c.state), /data-action="send"/);
  await c.stop();
  assert.deepEqual(calls.at(-1), ["farmhand.chat.stop", { chatId: "chat-1" }]);
});

test("a refused send keeps the user's message in the box", async () => {
  const { host } = fakeHost({ "farmhand.chat.start": { data: { code: ErrorCodes.signedOut } } });
  const c = new ChatController({ ...OPTS, host });
  c.setDraft("do the thing");
  await c.send();
  assert.equal(c.state.draft, "do the thing");
});

// F8, F9, exit banner.
test("F8 Claude Code missing or too old shows install and Check again, and the box is disabled", () => {
  for (const code of [ErrorCodes.claudeNotFound, ErrorCodes.claudeTooOld] as const) {
    const html = render({ ...base(), blocker: { code } });
    assert.match(
      html,
      /Farmhand needs Claude Code 2\.x or newer\. Install it, then press Check again\./,
    );
    assert.match(html, /Check again/);
    assert.match(html, /<textarea[^>]* disabled/);
  }
});

test("F9 a signed-out profile shows the profile name, Copy command and Check again", async () => {
  const { host } = fakeHost({ "farmhand.chat.start": { data: { code: ErrorCodes.signedOut } } });
  const c = new ChatController({ ...OPTS, host });
  c.setDraft("hi");
  await c.send();
  const html = render(c.state);
  assert.match(html, /Work isn't signed in\. Run <code>|Work isn't signed in\. Run `claude`/);
  assert.match(html, /data-command="CLAUDE_CONFIG_DIR=\/w claude"/);
  assert.match(html, /Check again/);
});

test("F1 a process that ends mid-turn shows the last stderr lines, Show output and Resume", () => {
  const { host } = fakeHost();
  const c = new ChatController({ ...OPTS, host });
  c.onState({ chatId: "x", state: "exited", stderrTail: ["boom <b>", "second"] });
  const html = render(c.state);
  assert.match(html, /Claude Code stopped before it finished\./);
  assert.match(html, /boom &lt;b&gt;\nsecond/);
  assert.match(html, /Show output[\s\S]*Resume/);
});

test("F1 loading shows the skeleton, and a past session replays into the list", async () => {
  assert.match(render({ ...base(), loading: true }), /skeleton-row/);
  const events: ChatEvent[] = [{ kind: "user", text: "old", attachments: [] }, text("m", "answer")];
  const host: ChatHost = { call: async <T>() => ({ events, total: 2 }) as T };
  const c = new ChatController({ ...OPTS, host });
  await c.open({ sessionId: "s9" });
  assert.equal(c.state.loading, false);
  assert.match(render(c.state), /old[\s\S]*answer/);
});

test("US-3 the resume command for the terminal names the profile folder when there is one", () => {
  assert.equal(resumeCommand("abc-123", null), "claude --resume abc-123");
  assert.equal(
    resumeCommand("abc", "/Users/me/.claude-work"),
    "CLAUDE_CONFIG_DIR=/Users/me/.claude-work claude --resume abc",
  );
  assert.equal(
    resumeCommand("abc", "/Users/my name/.c"),
    "CLAUDE_CONFIG_DIR='/Users/my name/.c' claude --resume abc",
  );
});

test("messages are escaped and Markdown never loads anything", () => {
  const html = renderMarkdown(
    "**bold** <img src=x onerror=a> `code` [link](http://evil)\n```ts\nlet a = <b>;\n```",
  );
  assert.match(html, /<strong>bold<\/strong>/);
  assert.ok(!html.includes("<img"));
  assert.match(html, /<code>code<\/code>/);
  assert.ok(!html.includes("<a "), "links stay text");
  assert.match(
    html,
    /<pre data-lang="ts"><button data-action="copy-code">Copy<\/button><code>let a = &lt;b&gt;;<\/code><\/pre>/,
  );
});

test("a user's message with HTML is shown as text", () => {
  const html = render({
    ...base(),
    transcript: replay([{ kind: "user", text: "<script>x</script>", attachments: [] }]),
  });
  assert.ok(!html.includes("<script>"));
});

test("FR-27 the chat header shows the profile and the folder it is pinned to", () => {
  const c = new ChatController({
    host: { call: async () => ({}) as never },
    root: "/work/demo/",
    profileId: "work",
    profileName: "Work",
    signInCommand: "claude",
  });
  const html = render(c.state);
  assert.match(html, /class="chip pin" title="\/work\/demo\/">Work · demo</);
  assert.equal(folderName("C:\\Users\\me\\proj"), "proj");
  const { pin: _pin, ...unpinned } = c.state;
  assert.doesNotMatch(render(unpinned), /class="chip pin"/);
});

// FR-24: the chat's own commands, and ↑ in an empty prompt.
test("FR-24 Stop runs the chat's stop, and Focus the Prompt asks the page to focus it", async () => {
  const { host, calls } = fakeHost();
  const c = new ChatController({ host, ...OPTS });
  await c.send().catch(() => undefined);
  calls.length = 0;
  assert.equal(c.command("farmhand.stop"), true);
  assert.equal(c.command("farmhand.focusPrompt"), true);
  assert.equal(c.focusRequest, "prompt");
  assert.equal(c.command("farmhand.resumeChat"), false, "it needs a chat to be picked first");
});

test("FR-24 ↑ in an empty prompt puts the last message back to edit, and not over a draft", () => {
  const { host } = fakeHost();
  const c = new ChatController({ host, ...OPTS });
  assert.equal(c.editLast(), false, "nothing to edit yet");
  c.onEvent({ kind: "user", text: "first", attachments: [] });
  c.onEvent({ kind: "user", text: "second", attachments: [] });
  assert.equal(c.editLast(), true);
  assert.equal(c.state.draft, "second");
  assert.equal(c.editLast(), false, "a draft is never overwritten");
});

// FR-11 (in this chat): ⌘F.
test("FR-11 find lists the messages that hold every word, ignoring case, tool output included", () => {
  const t = replay([
    { kind: "user", text: "Fix the Login bug", attachments: [] },
    delta("m1", "Looking at login.ts"),
    { kind: "toolUse", id: "t1", name: "Read", input: { path: "a" }, summary: "a" },
    { kind: "toolResult", id: "t1", ok: true, summary: "ok", output: "no match here" },
  ]);
  assert.deepEqual(findMatches(t, "login"), [0, 1]);
  assert.deepEqual(findMatches(t, "LOGIN bug"), [0]);
  assert.deepEqual(findMatches(t, "no match"), [2]);
  assert.deepEqual(findMatches(t, "  "), [], "an empty search matches nothing");
  assert.deepEqual(findMatches(t, "zzz"), []);
});

test("FR-11 next and previous wrap around, and with no matches stay at 0", () => {
  assert.equal(step(0, 3, 1), 1);
  assert.equal(step(2, 3, 1), 0);
  assert.equal(step(0, 3, -1), 2);
  assert.equal(step(0, 0, 1), 0);
});

test("FR-11 ⌘F opens the find bar, typing marks the hits, and Esc closes it", () => {
  const { host } = fakeHost();
  const c = new ChatController({ host, ...OPTS });
  c.onEvent({ kind: "user", text: "alpha", attachments: [] });
  c.onEvent({ kind: "user", text: "beta alpha", attachments: [] });
  assert.doesNotMatch(render(c.state), /class="find"/);
  c.command("farmhand.findInChat");
  assert.equal(c.focusRequest, "find");
  assert.match(render(c.state), /role="search"/);
  c.setFind("alpha");
  let html = render(c.state);
  assert.match(html, /1 of 2/);
  assert.equal(html.match(/class="find-hit"/g)?.length, 2);
  assert.match(html, /data-current="true"/);
  c.moveFind(1);
  html = render(c.state);
  assert.match(html, /2 of 2/);
  c.setFind("nothing");
  assert.match(render(c.state), /No matches/);
  c.closeFind();
  assert.doesNotMatch(render(c.state), /class="find"|find-hit/);
  assert.equal(c.state.find.query, "nothing", "reopening keeps the last words");
});

// FR-12: attachments and the / list.
test("FR-12 an image alone is a message, and attachments go out with it", () => {
  const image = { kind: "image" as const, path: "/s/a.png" };
  assert.equal(buildMessage("  ", new Set()), null);
  assert.deepEqual(buildMessage("", new Set(), [image])?.attachments, [image]);
  assert.equal(buildMessage("look", new Set(), [image])?.text, "look");
});

test("FR-12 a pasted image is saved by the sidecar, shows as a chip, goes with the message and can be removed", async () => {
  const { host, calls } = fakeHost();
  const attach: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.chat.attach") return { path: "/s/attachments/p.png" } as T;
      return host.call<T>(method, params);
    },
  };
  const c = new ChatController({ host: attach, ...OPTS });
  await c.attachImage("QUJD");
  const html = render(c.state);
  assert.match(html, /class="chip attachment" data-kind="image">p\.png/);
  assert.match(html, /data-action="send"[^>]*>Send/);
  assert.doesNotMatch(
    html.match(/<button data-action="send"[^>]*>/)?.[0] ?? "",
    /disabled/,
    "send is enabled with an image alone",
  );
  c.attachFile("/p/notes.md");
  c.removeAttachment(1);
  assert.equal(c.state.attachments?.length, 1);
  c.setDraft("what is this");
  await c.send();
  const sent = calls.find(([m]) => m === "farmhand.chat.start")?.[1] as {
    message: { attachments: unknown[] };
  };
  assert.deepEqual(sent.message.attachments, [{ kind: "image", path: "/s/attachments/p.png" }]);
  assert.deepEqual(c.state.attachments, [], "sent: the chips are gone");
});

test("FR-12 a refused image shows why, and a refused send keeps the image", async () => {
  const refuse: ChatHost = {
    async call<T>(method: string): Promise<T> {
      if (method === "farmhand.chat.attach")
        throw {
          message: "the image is larger than 5 MB",
          data: { code: ErrorCodes.messageUnsupported },
        };
      throw {
        message: "could not read the image a.png",
        data: { code: ErrorCodes.messageUnsupported },
      };
    },
  };
  const c = new ChatController({ host: refuse, ...OPTS });
  await c.attachImage("QUJD");
  assert.match(render(c.state), /role="alert">the image is larger than 5 MB/);
  c.attachFile("/p/a.png");
  c.setDraft("hi");
  await c.send();
  assert.equal(c.state.draft, "hi");
  assert.equal(c.state.attachments?.length, 1, "kept so nothing is lost");
  assert.match(render(c.state), /could not read the image a\.png/);
});

test("FR-12 / at the start of the prompt opens the command list, filtered as you type", async () => {
  assert.equal(slashQuery("/re", 3), "re");
  assert.equal(slashQuery("/", 1), "");
  assert.equal(slashQuery("look /re", 8), null, "only at the start");
  assert.equal(slashQuery("/review now", 11), null, "the word is done");
  const all = [
    { name: "compact", source: "claude" as const },
    { name: "review", source: "claude" as const },
    { name: "pr-review", source: "project" as const, kind: "skill" as const },
  ];
  assert.deepEqual(
    matchCommands(all, "rev").map((c) => c.name),
    ["review", "pr-review"],
  );
  assert.equal(matchCommands(all, "").length, 3);
  const { host } = fakeHost();
  const list: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.chat.commands") return { commands: all } as T;
      return host.call<T>(method, params);
    },
  };
  const c = new ChatController({ host: list, ...OPTS });
  await c.loadCommands();
  c.setDraft("/rev");
  const html = render(c.state);
  assert.match(html, /role="listbox"/);
  assert.match(
    html,
    /<strong>\/review<\/strong>.*<strong>\/pr-review<\/strong> <span class="chip">skill/s,
  );
  assert.doesNotMatch(html, /\/compact/);
  c.pickCommand("review");
  assert.equal(c.state.draft, "/review ");
  assert.doesNotMatch(render(c.state), /role="listbox"/);
});

// FR-37 / AC-13: re-sign-in per profile.
const SIGNED_OUT = { message: "Work isn't signed in", data: { code: ErrorCodes.signedOut } };

test("AC-13 a signed-out profile pauses the chat, Sign in again runs the login, and the message goes out when it is done", async () => {
  let refuse = true;
  const calls: Array<[string, unknown]> = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method === "farmhand.chat.start" && refuse) throw SIGNED_OUT;
      if (method === "farmhand.chat.start") return { chatId: "c1", sessionId: "s1" } as T;
      return {} as T;
    },
  };
  const c = new ChatController({ host, ...OPTS });
  c.setDraft("fix the build");
  await c.send();
  // Paused, not lost: the words are still in the box, with the sign-in choices.
  assert.equal(c.state.draft, "fix the build");
  const paused = render(c.state);
  assert.match(paused, /isn't signed in/);
  assert.match(paused, /data-action="sign-in-again"/);
  await c.signInAgain();
  assert.equal(calls.at(-1)?.[0], "farmhand.profiles.signIn");
  assert.deepEqual(calls.at(-1)?.[1], { id: "personal" });
  assert.match(render(c.state), /Waiting for the sign-in in your browser/);
  // Another profile signing in changes nothing here.
  await c.onProfileStatus({ profileId: "other", signedIn: true });
  assert.equal(c.state.blocker?.code, ErrorCodes.signedOut);
  // This profile is signed in again: the pause ends and the message is sent once, with no restart.
  refuse = false;
  await c.onProfileStatus({ profileId: "personal", signedIn: true });
  assert.equal(c.state.blocker, null);
  assert.equal(c.state.draft, "");
  assert.equal(c.chatId, "c1");
  assert.equal(calls.filter(([m]) => m === "farmhand.chat.start").length, 2);
});

test("AC-13 a turn that fails for want of a sign-in is sent again after the sign-in, once", async () => {
  const { host, calls } = fakeHost();
  const c = new ChatController({ host, ...OPTS });
  c.setDraft("write the tests");
  await c.send();
  await c.onProfileStatus({ profileId: "personal", signedIn: false });
  assert.equal(c.state.blocker?.code, ErrorCodes.signedOut);
  await c.onProfileStatus({ profileId: "personal", signedIn: true });
  await c.onProfileStatus({ profileId: "personal", signedIn: true });
  const sends = calls.filter(([m]) => m === "farmhand.chat.send");
  assert.equal(sends.length, 1, "sent again once, not on every status event");
  const sent = sends[0]?.[1] as { message: { text: string } } | undefined;
  assert.equal(sent?.message.text, "write the tests");
});

test("AC-13 a sign-in that does not finish says so and offers another try", async () => {
  const { host } = fakeHost();
  const c = new ChatController({ host, ...OPTS });
  await c.onProfileStatus({ profileId: "personal", signedIn: false });
  await c.onProfileStatus({ profileId: "personal", signedIn: false, signInFailed: true });
  const html = render(c.state);
  assert.match(html, /The sign-in did not finish/);
  assert.doesNotMatch(html, /sign-in-again"[^>]*disabled/);
});

function fakeGraft(there: boolean) {
  const opened: [string, string][] = [];
  return {
    opened,
    graft: {
      available: async () => there,
      project: async () => ({ id: "p1", root: "/p" }),
      lines: async () => ({ adds: 2, dels: 1 }),
      openDiff: async (project: string, file: string) => {
        opened.push([project, file]);
        return true;
      },
      openReview: async () => true,
      openFile: async () => true,
    },
  };
}

const edit = (c: ChatController, id: string, path: string) => {
  c.onEvent({ kind: "toolUse", id, name: "Edit", input: { file_path: path }, summary: path });
  c.onEvent({ kind: "toolResult", id, ok: true, summary: "done", output: "" });
};

test("FR-18 an edit row shows Graft's counts and opens the file's diff", async () => {
  const { graft, opened } = fakeGraft(true);
  const c = new ChatController({ ...OPTS, host: fakeHost().host, graft });
  edit(c, "t1", "/p/src/a.ts");
  edit(c, "t2", "/elsewhere/b.ts");
  await new Promise((r) => setImmediate(r));
  const html = render(c.state);
  assert.match(html, /class="adds">\+2<.*class="dels">−1<.*data-action="open-diff" data-id="t1"/);
  assert.doesNotMatch(html, /data-action="open-diff" data-id="t2"/);
  await c.openDiff("t1");
  assert.deepEqual(opened, [["p1", "src/a.ts"]]);
});

test("FR-18 without Graft an edit row has no Open diff", async () => {
  const c = new ChatController({ ...OPTS, host: fakeHost().host, graft: fakeGraft(false).graft });
  edit(c, "t1", "/p/a.ts");
  await new Promise((r) => setImmediate(r));
  assert.doesNotMatch(render(c.state), /open-diff/);
});

/** A sidecar that keeps one draft, as the real one does. */
function draftHost() {
  const calls: Array<[string, unknown]> = [];
  let draft: unknown = null;
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method === "farmhand.chat.draft") {
        const save = (params as { save?: unknown }).save;
        if (save !== undefined) draft = save;
        return (save === undefined ? { draft } : {}) as T;
      }
      if (method === "farmhand.chat.start") return { chatId: "chat-1", sessionId: "s1" } as T;
      if (method === "farmhand.chat.send") return { chatId: "chat-9" } as T;
      if (method === "farmhand.sessions.get")
        return { events: [{ kind: "user", text: "earlier", attachments: [] }], total: 1 } as T;
      return {} as T;
    },
  };
  return { host, calls };
}

const tick = () => new Promise((r) => setTimeout(r, 5));

test("FR-26 the next view opens the same chat with the same draft", async () => {
  const { host, calls } = draftHost();
  const first = new ChatController({ ...OPTS, host, draftDelay: 0 });
  first.setDraft("go");
  await first.send();
  first.setDraft("half a thought");
  first.attachFile("src/a.ts");
  await tick();

  const next = new ChatController({ ...OPTS, root: "/other", host, draftDelay: 0 });
  await next.takeDraft();
  assert.equal(next.chatId, "chat-1");
  assert.equal(next.state.draft, "half a thought");
  assert.deepEqual(next.state.attachments, [{ kind: "file", path: "src/a.ts" }]);
  assert.equal(next.state.pin?.folder, "/p", "the chat keeps its own folder");
  assert.equal(next.state.transcript.entries.length, 1);
  calls.length = 0;
  await next.send();
  assert.equal(calls[0]?.[0], "farmhand.chat.send");
});

test("FR-26 a view the user already typed in is not overwritten", async () => {
  const { host } = draftHost();
  const first = new ChatController({ ...OPTS, host, draftDelay: 0 });
  first.setDraft("old");
  await tick();
  const next = new ChatController({ ...OPTS, host, draftDelay: 0 });
  next.setDraft("new");
  await next.takeDraft();
  assert.equal(next.state.draft, "new");
});

test("FR-8 a message in a resumed session continues it instead of starting another", async () => {
  const { host, calls } = draftHost();
  const c = new ChatController({ ...OPTS, host });
  await c.open({ sessionId: "s7" });
  c.setDraft("more");
  await c.send();
  const sent = calls.find(([m]) => m === "farmhand.chat.send");
  assert.deepEqual(sent?.[1], {
    sessionId: "s7",
    root: "/p",
    profileId: "personal",
    message: { text: "more", attachments: [], mentions: [] },
  });
  assert.equal(c.chatId, "chat-9");
  assert.ok(!calls.some(([m]) => m === "farmhand.chat.start"));
});

/** A host with two profiles and two chats of the project. */
function profiledHost(current = "p2") {
  const calls: Array<[string, unknown]> = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method === "farmhand.profiles.list")
        return {
          profiles: [
            { id: "p1", name: "Personal", folder: null },
            { id: "p2", name: "Work", folder: "/w" },
          ],
          current,
        } as T;
      if (method === "farmhand.sessions.list")
        return { sessions: [{ id: "s9", title: "Fix the bug" }], cursor: null } as T;
      if (method === "farmhand.sessions.get") return { events: [], total: 0 } as T;
      if (method === "farmhand.chat.start") return { chatId: "chat-2", sessionId: "s2" } as T;
      return {} as T;
    },
  };
  return { host, calls };
}
const params = (calls: Array<[string, unknown]>, method: string) =>
  calls.filter(([m]) => m === method).map(([, p]) => p as Record<string, unknown>);

test("FR-24 New Chat empties the chat and starts the next one with the profile now shown", async () => {
  const { host, calls } = profiledHost();
  const c = new ChatController({ host, ...OPTS });
  await c.open({ sessionId: "s1" });
  c.onEvent({ kind: "user", text: "old", attachments: [] });
  assert.equal(c.command("farmhand.newChat"), true);
  await c.newChat();
  assert.equal(c.state.transcript.entries.length, 0);
  assert.equal(c.state.pin?.profile, "Work");
  c.setDraft("hello");
  await c.send();
  assert.equal(params(calls, "farmhand.chat.start")[0]?.["profileId"], "p2");
});

test("FR-24 resuming an archived chat reads it with the profile it belongs to", async () => {
  const { host, calls } = profiledHost();
  const c = new ChatController({ host, ...OPTS });
  await c.open({ sessionId: "s1", profileId: "p1" });
  assert.equal(params(calls, "farmhand.sessions.get")[0]?.["profileId"], "p1");
  assert.equal(c.state.pin?.profile, "Personal");
});

test("FR-24 Resume a Chat… offers this project's chats and opens the one picked", async () => {
  const { host, calls } = profiledHost();
  const c = new ChatController({ host, ...OPTS });
  const offered: unknown[] = [];
  await c.pickChat(async (items) => {
    offered.push(...items);
    return "s9";
  });
  assert.deepEqual(offered, [{ id: "s9", label: "Fix the bug" }]);
  assert.equal(params(calls, "farmhand.sessions.get")[0]?.["id"], "s9");
  const before = calls.length;
  await c.pickChat(async () => null);
  assert.equal(params(calls.slice(before), "farmhand.sessions.get").length, 0, "dismissed");
});

test("FR-24 a reply to the chat left behind does not take over the new one", async () => {
  let release = (): void => undefined;
  const held = new Promise<unknown>((r) => {
    release = () => r(null);
  });
  const { host } = profiledHost();
  const slow: ChatHost = {
    async call<T>(method: string, p?: unknown): Promise<T> {
      if (method === "farmhand.chat.start") await held;
      return host.call<T>(method, p);
    },
  };
  const c = new ChatController({ host: slow, ...OPTS });
  c.setDraft("first");
  const sending = c.send();
  await c.newChat();
  release();
  await sending;
  assert.equal(c.chatId, null);
});

/** A sidecar that keeps one draft, as the real one does, and a list of running chats. */
function modeHost() {
  let draft: unknown = null;
  const calls: string[] = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push(method);
      if (method === "farmhand.chat.draft") {
        const save = (params as { save?: unknown }).save;
        if (!save) return { draft } as T;
        draft = save;
        return {} as T;
      }
      if (method === "farmhand.chat.start") return { chatId: "chat-1", sessionId: "s1" } as T;
      if (method === "farmhand.sessions.get") return { events: [], total: 0 } as T;
      if (method === "farmhand.chat.running")
        return { chats: [{ chatId: "chat-1", sessionId: "s1", state: "running" }] } as T;
      if (method === "farmhand.sessions.list")
        return { sessions: [{ id: "s1", title: "Fix <it>" }], cursor: null } as T;
      return {} as T;
    },
  };
  return { host, calls };
}
const modes = (log: string[]) => ({
  show: async () => void log.push("show"),
  hide: async () => void log.push("hide"),
});

test("FR-26 AC-9 the chat, draft and scroll go to the companion and come back", async () => {
  const { host } = modeHost();
  const log: string[] = [];
  const bench = new ChatController({ host, ...OPTS, surface: "workbench", modes: modes(log) });
  bench.setDraft("go");
  await bench.send();
  bench.setDraft("half a thought");
  bench.scroll = () => 420;
  await bench.switchMode();
  assert.deepEqual(log, ["show"]);

  const side = new ChatController({ host, ...OPTS, surface: "companion", modes: modes(log) });
  await side.takeOver();
  assert.equal(side.chatId, "chat-1");
  assert.equal(side.state.draft, "half a thought");
  assert.equal(side.state.run, "running");
  assert.equal(side.scrollRequest, 420);
  side.setDraft("finished");
  await side.switchMode();
  assert.deepEqual(log, ["show", "hide"]);

  await bench.takeOver();
  assert.equal(bench.state.draft, "finished");
  assert.equal(bench.chatId, "chat-1");
});

test("FR-26 a view does not take over its own draft", async () => {
  const { host } = modeHost();
  const c = new ChatController({ host, ...OPTS, surface: "workbench", modes: modes([]) });
  c.setDraft("mine");
  await c.switchMode();
  c.setDraft("newer");
  await c.takeOver();
  assert.equal(c.state.draft, "newer");
});

test("FR-26 a Croft that cannot show the companion says so, and the chat stays", async () => {
  const { host } = modeHost();
  const c = new ChatController({
    host,
    ...OPTS,
    surface: "workbench",
    modes: {
      show: async () => {
        throw new Error("not served");
      },
      hide: async () => undefined,
    },
  });
  await c.switchMode();
  assert.match(render(c.state), /role="alert">This Croft can&#39;t show the companion/);
});

test("FR-26 the companion has a chat picker and the way back; the workbench only the button", async () => {
  const { host } = modeHost();
  const side = new ChatController({ host, ...OPTS, surface: "companion", modes: modes([]) });
  await side.loadChats();
  await side.open({ sessionId: "s1" });
  const html = render(side.state);
  assert.match(html, /<select data-pick[^>]*><option value="">New chat<\/option>/);
  assert.match(html, /<option value="s1" selected>Fix &lt;it&gt;<\/option>/);
  assert.match(html, /data-action="switch-mode">Open workbench</);
  const bench = new ChatController({ host, ...OPTS, surface: "workbench", modes: modes([]) });
  const page = render(bench.state);
  assert.doesNotMatch(page, /data-pick/);
  assert.match(page, /data-action="switch-mode">Move to companion</);
});

test("FR-26 moving to the companion docks it, and coming back opens the workbench", async () => {
  const sent: [string, unknown][] = [];
  const croft = {
    request: async (method: string, params: unknown) => void sent.push([method, params]),
  };
  const m = companionModes(croft);
  await m.show();
  await m.hide();
  assert.deepEqual(sent, [
    ["companions.dock", { viewId: "chat" }],
    ["companions.openWorkbench", { viewId: "chat" }],
  ]);
});

test("FR-27 the chat's tab names the project, not the id in Croft's address", () => {
  const { host } = modeHost();
  const root = "croft://local/7f3a9c/";
  const c = new ChatController({ host, ...OPTS, root, project: { root, name: "farmhand" } });
  const html = render(c.state);
  assert.match(html, /Work · farmhand</);
  assert.doesNotMatch(html, /7f3a9c/);
});

// FR-29: hand files and a note to a chat in another open project.
const TARGETS = [{ id: "p2", name: "Website", root: "croft://local/p2/" }];
function handoffSetup(fail: Record<string, unknown> = {}) {
  const calls: Array<[string, unknown]> = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method in fail) throw fail[method];
      if (method === "farmhand.chat.outputs") return { files: [{ path: "/p/a.md" }] } as T;
      if (method === "farmhand.profiles.list")
        return { profiles: [{ id: "work", name: "Work" }], current: "work" } as T;
      if (method === "farmhand.handoff.prepare") return { handoffId: "h1" } as T;
      if (method === "farmhand.handoff.send") return { chatId: "c2", copied: ["in/a.md"] } as T;
      return {} as T;
    },
  };
  const c = new ChatController({ ...OPTS, host, projects: async () => TARGETS });
  c.chatId = "chat-1";
  return { c, calls };
}

test("FR-29 the panel offers the files the chat wrote and the open projects", async () => {
  const { c } = handoffSetup();
  await c.openHandoff();
  const html = render(c.state);
  assert.match(html, /data-handoff="files"[^>]*>\/p\/a\.md</);
  assert.match(html, /Website · Work/);
});

test("FR-29 sending prepares, sends to the chosen project and says where the files went", async () => {
  const { c, calls } = handoffSetup();
  await c.openHandoff();
  c.editHandoff("note", "look");
  c.editHandoff("destination", "in");
  await c.sendHandoff();
  assert.deepEqual(calls.at(-2), [
    "farmhand.handoff.prepare",
    { fromChatId: "chat-1", files: ["/p/a.md"], note: "look" },
  ]);
  assert.deepEqual(calls.at(-1), [
    "farmhand.handoff.send",
    { handoffId: "h1", destination: "in", to: { profileId: "work", root: "croft://local/p2/" } },
  ]);
  assert.match(render(c.state), /Handed off to Website · Work: in\/a\.md/);
  assert.doesNotMatch(render(c.state), /data-handoff="note"/);
});

test("FR-29 a refused copy keeps the panel and says why", async () => {
  const { c } = handoffSetup({ "farmhand.handoff.send": { message: "a.md was not copied." } });
  await c.openHandoff();
  await c.sendHandoff();
  const html = render(c.state);
  assert.match(html, /a\.md was not copied\./);
  assert.match(html, /data-handoff="note"/);
});

test("FR-29 a chat that has not started has nothing to hand off", () => {
  assert.doesNotMatch(render(base()), /data-action="handoff"/);
});

test("FR-29 a resumed chat with no message yet says what to do first", async () => {
  const { c } = handoffSetup();
  c.chatId = null;
  await c.openHandoff();
  assert.match(render(c.state), /Send a message in this chat first/);
});
// Tend's "Ask Farmhand about this" (Tend FR-25): the reference goes into the prompt, never to Claude.
function askHost(asks: unknown[]) {
  const calls: Array<[string, unknown]> = [];
  const host: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      calls.push([method, params]);
      if (method === "farmhand.ask.take") return { asks: asks.splice(0) } as T;
      if (method === "farmhand.chat.start") return { chatId: "chat-1", sessionId: "s1" } as T;
      return {} as T;
    },
  };
  return { host, calls };
}
const ask = {
  root: "/p",
  path: "lib/main.dart",
  startLine: 12,
  endLine: 14,
  text: "class Greeting {}",
  unsaved: true,
  languageId: "dart",
  symbol: "Greeting",
};

test("Tend FR-25 a reference is added to the prompt after what is typed, and not sent", async () => {
  const { host, calls } = askHost([ask]);
  const c = new ChatController({ host, ...OPTS });
  c.setDraft("why?");
  await c.takeAsks();
  assert.equal(
    c.state.draft,
    "why?\n\nlib/main.dart, lines 12–14 (Greeting, unsaved changes)\n```dart\nclass Greeting {}\n```\n\n",
  );
  assert.equal(c.focusRequest, "prompt");
  assert.ok(!calls.some(([m]) => m === "farmhand.chat.start" || m === "farmhand.chat.send"));
});

test("Tend FR-25 one line, no text, and code holding a fence", async () => {
  const { languageId: _l, symbol: _s, ...plain } = ask;
  const { host } = askHost([
    { ...plain, endLine: 12, text: "", unsaved: false },
    { ...plain, text: "a\n```\nb", unsaved: false },
  ]);
  const c = new ChatController({ host, ...OPTS });
  await c.takeAsks();
  assert.equal(
    c.state.draft,
    "lib/main.dart, line 12\n\nlib/main.dart, lines 12–14\n````\na\n```\nb\n````\n\n",
  );
});

test("Tend FR-25 a reference from another project starts a chat there and keeps the draft", async () => {
  const { host, calls } = askHost([]);
  const c = new ChatController({ host, ...OPTS });
  c.setDraft("first");
  await c.send();
  c.setDraft("why?");
  const asks = [{ ...ask, root: "/q" }];
  const other: ChatHost = {
    async call<T>(method: string, params?: unknown): Promise<T> {
      if (method === "farmhand.ask.take") return { asks } as T;
      return host.call<T>(method, params);
    },
  };
  Object.assign(c, { o: { ...OPTS, host: other } });
  await c.takeAsks();
  assert.equal(c.chatId, null);
  assert.match(c.state.draft, /^why\?\n\nlib\/main\.dart/);
  calls.length = 0;
  await c.send();
  const start = calls.find(([m]) => m === "farmhand.chat.start");
  assert.equal((start?.[1] as { root: string } | undefined)?.root, "/q");
});

test("Tend FR-25 a helper that cannot answer leaves the prompt as it is", async () => {
  const { host } = fakeHost({ "farmhand.ask.take": new Error("gone") });
  const c = new ChatController({ host, ...OPTS });
  c.setDraft("why?");
  await c.takeAsks();
  assert.equal(c.state.draft, "why?");
});
