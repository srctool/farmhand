// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** F2 as an HTML string: one function of the state, so every state is testable (04 - UI Specification › States). */

import type { ArchivedSession } from "@srctool/farmhand-protocol";
import type { State } from "./controller.js";
import { escapeHtml, filterByTitle } from "./model.js";
import { groupFamilies, type Row } from "./tree.js";

const STATE_LABEL = { running: "Running", waiting: "Waiting for you", idle: "" } as const;

export function render(state: State, now: number): string {
  const profile = state.profiles.find((p) => p.id === state.current);
  const name = escapeHtml(profile?.name ?? "Profile");
  const header = `<header><button data-action="profile-menu" aria-haspopup="menu">${escapeHtml(
    profile?.icon ?? "",
  )} ${name}${
    profile?.signedIn === false
      ? ' <span class="badge" data-badge="signed-out">Signed out</span>'
      : ""
  }</button><button data-action="new-chat">New chat</button>
<input type="search" placeholder="Search chats" value="${escapeHtml(state.query)}" aria-label="Search chats"></header>`;
  return `${header}<div class="list">${body(state, now, name)}</div>${archivedSection(state)}`;
}

/** The Archived section: a closed heading, or a search box and the rows of every profile. */
function archivedSection(state: State): string {
  const a = state.archived;
  const heading = `<h3><button data-action="toggle-archived" aria-expanded="${a.open}">${a.open ? "▾" : "▸"} Archived</button></h3>`;
  if (!a.open) return `<section class="archived">${heading}</section>`;
  const rows =
    a.status === "loading" && a.rows.length === 0
      ? `<div class="skeleton" aria-busy="true"><div class="row skeleton-row"></div></div>`
      : a.status === "error"
        ? `<div class="error" role="alert"><p>Couldn't read archived chats.</p><button data-action="retry-archived">Retry</button></div>`
        : a.rows.length === 0
          ? `<div class="empty"><p>${a.query.trim() ? `No archived chats match “${escapeHtml(a.query)}”.` : "No archived chats."}</p></div>`
          : a.rows.map(archivedRow).join("");
  return `<section class="archived">${heading}<input type="search" data-archived placeholder="Search archived chats" value="${escapeHtml(a.query)}" aria-label="Search archived chats"><div class="list">${rows}</div></section>`;
}

function archivedRow(s: ArchivedSession): string {
  const folder = s.folder.split(/[\\/]/).filter(Boolean).pop() ?? s.folder;
  const back =
    s.source === "farmhand"
      ? `<button data-action="unarchive" data-id="${escapeHtml(s.id)}">Bring back</button>`
      : `<span class="chip" title="Archived in Claude desktop; bring it back there">Claude desktop</span>`;
  return `<div class="row archived-row" role="button" tabindex="0" data-id="${escapeHtml(s.id)}" data-profile="${escapeHtml(s.profileId ?? "")}"><span class="title">${escapeHtml(s.title)}</span><span class="chip">${escapeHtml(s.profileName)}</span><span class="folder" title="${escapeHtml(s.folder)}">${escapeHtml(folder)}</span>${back}</div>`;
}

function body(state: State, now: number, profileName: string): string {
  if (state.status === "loading") {
    return `<div class="skeleton" aria-busy="true">${'<div class="row skeleton-row"></div>'.repeat(5)}</div>`;
  }
  if (state.status === "error") {
    return `<div class="error" role="alert"><p>Couldn't read chats for ${profileName}.</p><button data-action="retry">Retry</button></div>`;
  }
  if (state.sessions.length === 0) {
    return `<div class="empty"><p>No chats in this project yet.</p><button data-action="new-chat">New chat</button></div>`;
  }
  const shown = filterByTitle(state.sessions, state.query, state.text.ids);
  if (shown.length === 0)
    return state.text.pending
      ? searchNote(state)
      : `${searchNote(state)}<div class="empty"><p>No chats match “${escapeHtml(state.query)}”.</p></div>`;
  return `${searchNote(state)}${groupFamilies(
    state.sessions,
    state.query,
    state.collapsed,
    now,
    state.text.ids,
  )
    .map((g) => `<section><h3>${escapeHtml(g.label)}</h3>${g.rows.map(row).join("")}</section>`)
    .join("")}`;
}

/** What the text search is doing, under the search box (FR-11). */
function searchNote(state: State): string {
  if (state.query.trim() === "") return "";
  if (state.text.pending)
    return `<p class="note" aria-live="polite">Searching the text of chats…</p>`;
  if (state.text.partial) return `<p class="note">Older chats were checked by title only.</p>`;
  return "";
}

function row({ session: s, depth, descendants, collapsed }: Row): string {
  const label = STATE_LABEL[s.state];
  const fold =
    descendants > 0
      ? `<button class="fold" data-action="toggle-children" data-id="${escapeHtml(s.id)}" aria-expanded="${!collapsed}" aria-label="${collapsed ? "Show" : "Hide"} child chats">${collapsed ? "▸" : "▾"} ${descendants}</button>`
      : "";
  return `<div class="row${depth > 0 ? " child" : ""}" role="button" tabindex="0" data-id="${escapeHtml(s.id)}" data-depth="${depth}" data-state="${s.state}" style="padding-left:${depth * 16}px">${
    s.pinned ? '<span class="pin" aria-label="Pinned">📌</span>' : ""
  }<span class="title">${escapeHtml(s.title)}</span>${label ? `<span class="chip">${label}</span>` : ""}${fold}</div>`;
}
