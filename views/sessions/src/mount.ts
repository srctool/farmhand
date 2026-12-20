// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Puts the session list on a page: renders on every state change and turns clicks into controller calls. */

import type { Host } from "@srctool/farmhand-protocol";
import { SessionsController } from "./controller.js";
import { render } from "./render.js";

export interface Callbacks {
  /** The user opened a session, or asked for a new chat (`null`). */
  open(sessionId: string | null, profileId?: string | null): void;
}

export function mount(
  el: HTMLElement,
  host: Host,
  root: string,
  callbacks: Callbacks,
): SessionsController {
  const controller = new SessionsController({ host, root });
  const paint = () => {
    // The search box keeps focus and caret across repaints.
    const had = el.querySelector("input[type=search]") === document.activeElement;
    el.innerHTML = render(controller.state, Date.now());
    const input = el.querySelector<HTMLInputElement>("input[type=search]");
    if (had && input) {
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    }
  };
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  controller.subscribe(paint);
  el.addEventListener("input", (e) => {
    if (!(e.target instanceof HTMLInputElement)) return;
    if (e.target.dataset.archived !== undefined) void controller.searchArchived(e.target.value);
    else {
      controller.setQuery(e.target.value);
      // The text search waits for a pause in typing: it reads files.
      if (searchTimer) clearTimeout(searchTimer);
      searchTimer = setTimeout(() => void controller.searchText(), 300);
    }
  });
  el.addEventListener("click", (e) => {
    const target = e.target instanceof Element ? e.target : null;
    const action = target?.closest<HTMLElement>("[data-action]")?.dataset.action;
    if (action === "new-chat") callbacks.open(null);
    else if (action === "retry") void controller.load();
    else if (action === "toggle-archived") void controller.toggleArchived();
    else if (action === "retry-archived") void controller.loadArchived();
    else if (action === "unarchive") {
      const id = target?.closest<HTMLElement>("[data-id]")?.dataset.id;
      if (id) void controller.archive(id, false);
    } else if (target?.closest(".archived-row")) {
      const row = target.closest<HTMLElement>(".archived-row");
      if (row?.dataset.id) callbacks.open(row.dataset.id, row.dataset.profile || null);
    } else if (action === "toggle-children") {
      const id = target?.closest<HTMLElement>("[data-id]")?.dataset.id;
      if (id) controller.toggleChildren(id);
    } else {
      const id = target?.closest<HTMLElement>(".row[data-id]")?.dataset.id;
      if (id) callbacks.open(id);
    }
  });
  void controller.load();
  return controller;
}
