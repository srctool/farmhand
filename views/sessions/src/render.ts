// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** F2 as an HTML string: one function of the state, so every state is testable (04 - UI Specification › States). */

import type { State } from "./controller.js";
import { escapeHtml, filterByTitle, groupByDay } from "./model.js";

const STATE_LABEL = { running: "Running", waiting: "Waiting for you", idle: "" } as const;

export function render(state: State, now: number): string {
  const profile = state.profiles.find((p) => p.id === state.current);
  const name = escapeHtml(profile?.name ?? "Profile");
  const header = `<header><button data-action="profile-menu" aria-haspopup="menu">${escapeHtml(
    profile?.icon ?? "",
  )} ${name}</button><button data-action="new-chat">New chat</button>
<input type="search" placeholder="Search chats" value="${escapeHtml(state.query)}" aria-label="Search chats"></header>`;
  return `${header}<div class="list">${body(state, now, name)}</div>`;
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
  const shown = filterByTitle(state.sessions, state.query);
  if (shown.length === 0)
    return `<div class="empty"><p>No chats match “${escapeHtml(state.query)}”.</p></div>`;
  return groupByDay(shown, now)
    .map(
      (g) =>
        `<section><h3>${escapeHtml(g.label)}</h3>${g.sessions
          .map((s) => {
            const label = STATE_LABEL[s.state];
            return `<div class="row" role="button" tabindex="0" data-id="${escapeHtml(s.id)}" data-state="${s.state}">${
              s.pinned ? '<span class="pin" aria-label="Pinned">📌</span>' : ""
            }<span class="title">${escapeHtml(s.title)}</span>${
              label ? `<span class="chip">${label}</span>` : ""
            }</div>`;
          })
          .join("")}</section>`,
    )
    .join("");
}
