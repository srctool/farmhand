// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** F1 and its banners as HTML strings: a pure function of the state, so each state is testable. */

import type { Attachment, RunState, SlashCommand } from "@srctool/farmhand-protocol";
import { ErrorCodes } from "@srctool/farmhand-protocol";
import { type FindState, findMatches } from "./find.js";
import { escapeHtml, renderMarkdown } from "./markdown.js";
import { matchCommands, slashQuery } from "./prompt.js";
import type { Entry, Transcript } from "./transcript.js";

/** Why the chat cannot run, from the Protocol's error codes. */
export type Blocker =
  | { code: typeof ErrorCodes.claudeNotFound }
  | { code: typeof ErrorCodes.claudeTooOld; found?: string }
  | { code: typeof ErrorCodes.signedOut; profile: string; command: string }
  | { code: typeof ErrorCodes.profileFolderMissing; folder: string };

export interface RowDiff {
  /** The path inside the open project. */
  file: string;
  adds: number | null;
  dels: number | null;
}

export interface ViewState {
  title: string;
  run: RunState | "none";
  transcript: Transcript;
  blocker: Blocker | null;
  /** Set when the process ended without finishing a turn. */
  exited: { stderrTail: string[] } | null;
  loading: boolean;
  /** FR-26: which surface this is; left out, there is no mode button. */
  surface?: "workbench" | "companion";
  /** The companion's picker: chats of this project. */
  chats?: { id: string; label: string }[];
  /** The session shown, `null` for a chat not started. */
  current?: string | null;
  modeError?: string | null;
  /** FR-29: the open handoff panel. */
  handoff?: HandoffPanel | null;
  /** What the last handoff did. */
  handoffNotice?: string | null;
  /** Tool rows the user expanded. */
  expanded: ReadonlySet<string>;
  /** Tool results shown in full. */
  showAll: ReadonlySet<string>;
  draft: string;
  /** Edit rows whose file Graft can show (FR-18), by tool-use id. */
  diffs?: Map<string, RowDiff>;
  /** Why the last diff did not open. */
  diffError?: string | null;
  /** What the chat is pinned to (FR-27), shown on its tab. */
  pin?: { profile: string; folder: string };
  find: FindState;
  /** Images and files waiting to be sent with the next message (FR-12). */
  attachments?: Attachment[];
  /** The `/` list; empty until it is loaded. */
  commands?: SlashCommand[];
  /** Why the last attachment was refused, shown above the prompt. */
  attachError?: string | null;
  /** "Sign in again" is waiting for the browser, or ended without signing in (FR-37). */
  signingIn?: "waiting" | "failed" | null;
}

export interface HandoffPanel {
  /** One path per line. */
  files: string;
  note: string;
  destination: string;
  targets: { label: string; profileId: string; root: string }[];
  target: number;
  busy: boolean;
  error: string | null;
}

/** The last part of a folder path, for the tab: `/work/demo/` is `demo`. */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export const OUTPUT_LIMIT = 2000;

const RUN_LABEL: Record<RunState | "none", string> = {
  none: "",
  starting: "Starting",
  running: "Running",
  waiting: "Waiting for you",
  idle: "",
  exited: "Stopped",
};

export function render(s: ViewState): string {
  const banner = blocker(s.blocker, s.signingIn);
  const title =
    s.surface === "companion"
      ? picker(s)
      : `<h2 data-action="rename" title="Double-click to rename">${escapeHtml(s.title)}</h2>`;
  const mode = s.surface
    ? `<button data-action="switch-mode">${s.surface === "companion" ? "Open workbench" : "Move to companion"}</button>`
    : "";
  const modeError = s.modeError
    ? `<p class="error" role="alert">${escapeHtml(s.modeError)}</p>`
    : "";
  return `<header>${title}${
    RUN_LABEL[s.run] ? `<span class="chip">${RUN_LABEL[s.run]}</span>` : ""
  }${
    s.pin
      ? `<span class="chip pin" title="${escapeHtml(s.pin.folder)}">${escapeHtml(s.pin.profile)} · ${escapeHtml(folderName(s.pin.folder))}</span>`
      : ""
  }${
    s.current ? '<button data-action="handoff">Hand off…</button>' : ""
  }${mode}<button data-action="menu" aria-haspopup="menu" aria-label="More">⋯</button></header>${modeError}${handoffPanel(s)}${banner}${findBar(s)}<div class="messages" aria-live="polite">${
    s.loading ? skeleton() : entries(s)
  }</div>${s.exited ? exited(s.exited.stderrTail) : ""}${promptBox(s, banner !== "")}`;
}

/** F12: files, a note, where they go. Croft asks before each file is copied. */
function handoffPanel(s: ViewState): string {
  const notice = s.handoffNotice
    ? `<p class="note" role="status">${escapeHtml(s.handoffNotice)}</p>`
    : "";
  const h = s.handoff;
  if (!h) return notice;
  const targets = h.targets
    .map(
      (t, i) =>
        `<option value="${i}"${i === h.target ? " selected" : ""}>${escapeHtml(t.label)}</option>`,
    )
    .join("");
  const error = h.error ? `<p class="error" role="alert">${escapeHtml(h.error)}</p>` : "";
  return `<section class="handoff" aria-label="Hand off"><label>To<select data-handoff="target">${targets}</select></label><label>Files, one per line<textarea data-handoff="files" rows="3">${escapeHtml(h.files)}</textarea></label><label>Folder in that project<input data-handoff="destination" value="${escapeHtml(h.destination)}" /></label><label>Note<textarea data-handoff="note" rows="3">${escapeHtml(h.note)}</textarea></label>${error}<button class="primary" data-action="handoff-send"${h.busy || !h.targets.length ? " disabled" : ""}>Send</button> <button data-action="handoff-cancel">Cancel</button></section>`;
}

/** The companion's header: the session list, collapsed to one menu (FR-26). */
function picker(s: ViewState): string {
  const options = (s.chats ?? [])
    .map(
      (c) =>
        `<option value="${escapeHtml(c.id)}"${c.id === s.current ? " selected" : ""}>${escapeHtml(c.label)}</option>`,
    )
    .join("");
  return `<select data-pick aria-label="Chat"><option value="">New chat</option>${options}</select>`;
}

/** The messages, with those that hold the search marked and the current one flagged. */
function entries(s: ViewState): string {
  const hits = s.find.open ? findMatches(s.transcript, s.find.query) : [];
  return s.transcript.entries
    .map((e, i) => {
      const at = hits.indexOf(i);
      const html = entry(e, s);
      return at < 0
        ? html
        : `<div class="find-hit" data-current="${at === s.find.current}">${html}</div>`;
    })
    .join("");
}

/** The find bar: a box, "2 of 5", previous and next, close. */
function findBar(s: ViewState): string {
  if (!s.find.open) return "";
  const n = findMatches(s.transcript, s.find.query).length;
  const status =
    s.find.query.trim() === "" ? "" : n === 0 ? "No matches" : `${s.find.current + 1} of ${n}`;
  return `<div class="find" role="search"><input type="search" data-find placeholder="Find in this chat" aria-label="Find in this chat" value="${escapeHtml(s.find.query)}"><span class="count" aria-live="polite">${status}</span><button data-action="find-prev" aria-label="Previous match"${n === 0 ? " disabled" : ""}>↑</button><button data-action="find-next" aria-label="Next match"${n === 0 ? " disabled" : ""}>↓</button><button data-action="find-close" aria-label="Close find">✕</button></div>`;
}

function skeleton(): string {
  return `<div class="skeleton" aria-busy="true">${'<div class="skeleton-row"></div>'.repeat(3)}</div>`;
}

/** F8 and F9: the two ways the chat cannot start. */
function blocker(b: Blocker | null, signingIn: ViewState["signingIn"]): string {
  if (!b) return "";
  switch (b.code) {
    case ErrorCodes.claudeNotFound:
    case ErrorCodes.claudeTooOld:
      return `<div class="blocker" role="alert"><p>Farmhand needs Claude Code 2.x or newer. Install it, then press Check again.</p><a data-action="install-docs">Install Claude Code</a> <button data-action="check-again">Check again</button></div>`;
    case ErrorCodes.signedOut:
      return `<div class="blocker" role="alert"><p>${escapeHtml(b.profile)} isn't signed in. Run \`claude\` in a terminal with this profile to sign in.</p><button data-action="sign-in-again" class="primary"${signingIn === "waiting" ? " disabled" : ""}>Sign in again</button> <button data-action="copy-command" data-command="${escapeHtml(b.command)}">Copy command</button> <button data-action="check-again">Check again</button>${
        signingIn === "waiting"
          ? '<p class="note">Waiting for the sign-in in your browser…</p>'
          : signingIn === "failed"
            ? '<p class="note">The sign-in did not finish. Try again.</p>'
            : ""
      }</div>`;
    case ErrorCodes.profileFolderMissing:
      return `<div class="blocker" role="alert"><p>The folder ${escapeHtml(b.folder)} doesn't exist.</p><button data-action="check-again">Check again</button></div>`;
  }
}

function exited(tail: string[]): string {
  const lines = tail.length ? `<pre class="stderr">${escapeHtml(tail.join("\n"))}</pre>` : "";
  return `<div class="banner" role="alert"><p>Claude Code stopped before it finished.</p>${lines}<button data-action="show-output">Show output</button> <button data-action="resume">Resume</button></div>`;
}

function entry(e: Entry, s: ViewState): string {
  switch (e.type) {
    case "user":
      return `<div class="msg user"><div class="bubble">${escapeHtml(e.text).replaceAll("\n", "<br>")}</div>${e.attachments
        .map(
          (a) => `<span class="chip attachment" data-kind="${a.kind}">${escapeHtml(a.path)}</span>`,
        )
        .join("")}</div>`;
    case "assistant":
      return `<div class="msg assistant">${renderMarkdown(e.text, e.streaming)}</div>`;
    case "tool":
      return tool(e, s);
    case "checklist":
      return `<ul class="checklist" data-kind="${e.kind}">${e.items
        .map(
          (i) =>
            `<li class="${i.done ? "done" : ""}">${i.done ? "<s>" : ""}${escapeHtml(i.text)}${i.done ? "</s>" : ""}</li>`,
        )
        .join("")}</ul>`;
    case "permission":
      return e.answered
        ? `<div class="permission answered">${escapeHtml(e.tool)}: answered</div>`
        : permission(e);
    case "unsupported":
      return `<div class="unsupported" title="${escapeHtml(e.raw.slice(0, 500))}">Unsupported message</div>`;
  }
}

function rowDiff(id: string, s: ViewState): string {
  const d = s.diffs?.get(id);
  if (!d) return "";
  const counts =
    d.adds === null || d.dels === null
      ? ""
      : `<span class="adds">+${d.adds}</span> <span class="dels">−${d.dels}</span> `;
  return `${counts}<button data-action="open-diff" data-id="${escapeHtml(id)}">Open diff</button>`;
}

function tool(e: Entry & { type: "tool" }, s: ViewState): string {
  const open = s.expanded.has(e.id);
  const status = e.result === null ? "running" : e.result.ok ? "ok" : "failed";
  const row = `<div class="tool-row" role="button" tabindex="0" data-action="toggle-tool" data-id="${escapeHtml(e.id)}" data-status="${status}" aria-expanded="${open}">${
    open ? "▾" : "▸"
  } <strong>${escapeHtml(e.name)}</strong> <span class="input">${escapeHtml(e.summary)}</span> <span class="result">${escapeHtml(e.result?.summary ?? "")}</span>${
    e.name.endsWith("tend_run") ? `<span class="chip">In Tend</span>` : ""
  }${rowDiff(e.id, s)}</div>`;
  if (!open) return row;
  const out = e.result?.output ?? "";
  const full = s.showAll.has(e.id) || out.length <= OUTPUT_LIMIT;
  return `${row}<div class="tool-body"><pre class="input">${escapeHtml(JSON.stringify(e.input, null, 2) ?? "")}</pre><pre class="output">${escapeHtml(
    full ? out : out.slice(0, OUTPUT_LIMIT),
  )}</pre>${full ? "" : `<button data-action="show-all" data-id="${escapeHtml(e.id)}">Show all</button>`}</div>`;
}

function permission(e: Entry & { type: "permission" }): string {
  return `<div class="permission" role="alertdialog" aria-label="Permission request" data-request="${escapeHtml(e.requestId)}"><p><strong>${escapeHtml(e.tool)}</strong> <code>${escapeHtml(e.summary)}</code></p><button class="primary" data-action="allow-once">Allow once</button> <button data-action="allow-chat">Allow for this chat</button> <button data-action="deny">Deny</button></div>`;
}

function promptBox(s: ViewState, blocked: boolean): string {
  const diffError = s.diffError
    ? `<p class="error" role="alert">${escapeHtml(s.diffError)}</p>`
    : "";
  const running = s.run === "running" || s.run === "starting" || s.run === "waiting";
  const files = s.attachments ?? [];
  const chips = files.length
    ? `<div class="attachments">${files
        .map(
          (a, i) =>
            `<span class="chip attachment" data-kind="${a.kind}">${escapeHtml(folderName(a.path))}<button data-action="remove-attachment" data-id="${i}" aria-label="Remove ${escapeHtml(folderName(a.path))}">✕</button></span>`,
        )
        .join("")}</div>`
    : "";
  const error = s.attachError
    ? `<p class="attach-error" role="alert">${escapeHtml(s.attachError)}</p>`
    : "";
  const q = slashQuery(s.draft, s.draft.length);
  const hits = q === null ? [] : matchCommands(s.commands ?? [], q);
  const menu = hits.length
    ? `<ul class="slash" role="listbox" aria-label="Commands and skills">${hits
        .map(
          (c) =>
            `<li role="option" data-action="pick-command" data-id="${escapeHtml(c.name)}"><strong>/${escapeHtml(c.name)}</strong>${c.kind === "skill" ? ' <span class="chip">skill</span>' : ""}</li>`,
        )
        .join("")}</ul>`
    : "";
  return `<footer>${diffError}${menu}${error}${chips}<textarea aria-label="Message" rows="2" ${blocked ? "disabled" : ""}>${escapeHtml(s.draft)}</textarea>${
    running
      ? '<button data-action="stop" aria-label="Stop">Stop</button>'
      : `<button data-action="send" class="primary" ${blocked || (!s.draft.trim() && files.length === 0) ? "disabled" : ""}>Send</button>`
  }</footer>`;
}
