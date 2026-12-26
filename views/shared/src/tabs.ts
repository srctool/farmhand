// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/**
 * Open chat tabs, their drafts and scroll positions, and how they are frozen and restored (FR-27;
 * Architecture › State and freezing). The snapshot holds ids and the user's own unsent text only:
 * never transcripts or credentials, which are read again from Claude Code's store (FH-3).
 */

export const STATE_VERSION = 1;
export const MAX_TABS = 50;
/** Longest draft kept in a snapshot; a longer one is cut, never dropped. */
export const MAX_DRAFT = 20_000;

export interface Tab {
  /** The Claude Code session; `null` for a chat not started yet (only its draft is kept). */
  sessionId: string | null;
  profileId: string;
  root: string;
  title: string;
  draft: string;
  /** Scroll position of the message list, in pixels from the top. */
  scroll: number;
}

export interface TabsState {
  tabs: Tab[];
  /** Index into `tabs`; `-1` when none is open. */
  active: number;
}

export const emptyTabs = (): TabsState => ({ tabs: [], active: -1 });

const str = (v: unknown, max = 500): string | null =>
  typeof v === "string" && v.length > 0 ? v.slice(0, max) : null;

/** The JSON the host stores for `lifecycle.saveState`. */
export function snapshot(state: TabsState): unknown {
  return {
    version: STATE_VERSION,
    active: state.active,
    tabs: state.tabs.slice(0, MAX_TABS).map((t) => ({
      sessionId: t.sessionId,
      profileId: t.profileId,
      root: t.root,
      title: t.title,
      draft: t.draft.slice(0, MAX_DRAFT),
      scroll: Math.max(0, Math.round(t.scroll)),
    })),
  };
}

export interface RestoreOptions {
  /** Whether a session still exists in the store; a tab for a deleted session is dropped. */
  exists?: (sessionId: string, profileId: string) => boolean;
}

/**
 * Reads a snapshot back. Anything unexpected (another version, a hand-edited file, a partly written
 * one) gives what can be trusted, never an exception: a broken snapshot must not stop Farmhand opening.
 */
export function restore(saved: unknown, options: RestoreOptions = {}): TabsState {
  const root = saved as { version?: unknown; tabs?: unknown; active?: unknown } | null;
  if (
    !root ||
    typeof root !== "object" ||
    root.version !== STATE_VERSION ||
    !Array.isArray(root.tabs)
  ) {
    return emptyTabs();
  }
  const wasActive = typeof root.active === "number" ? root.active : -1;
  const tabs: Tab[] = [];
  let active = -1;
  const seen = new Set<string>();
  root.tabs.slice(0, MAX_TABS).forEach((raw: unknown, index: number) => {
    const t = raw as Record<string, unknown> | null;
    const profileId = str(t?.profileId);
    const rootPath = str(t?.root, 4096);
    if (!t || !profileId || !rootPath) return;
    const sessionId = str(t.sessionId);
    if (sessionId) {
      if (seen.has(`${profileId}/${sessionId}`)) return;
      seen.add(`${profileId}/${sessionId}`);
      if (options.exists && !options.exists(sessionId, profileId)) return;
    }
    const draft = typeof t.draft === "string" ? t.draft.slice(0, MAX_DRAFT) : "";
    // A chat that was never started has nothing to come back to except its draft.
    if (!sessionId && !draft) return;
    if (index === wasActive) active = tabs.length;
    tabs.push({
      sessionId,
      profileId,
      root: rootPath,
      title: str(t.title, 200) ?? "Chat",
      draft,
      scroll: typeof t.scroll === "number" && Number.isFinite(t.scroll) ? Math.max(0, t.scroll) : 0,
    });
  });
  return { tabs, active: tabs.length === 0 ? -1 : Math.max(active, 0) };
}

/** Whether a frozen Farmhand must stay live: any chat still running keeps it (`keepAlive`). */
export function keepAlive(runStates: Iterable<string>): boolean {
  for (const s of runStates)
    if (s === "starting" || s === "running" || s === "waiting") return true;
  return false;
}

/** The open tabs and what changes them. */
export class Tabs {
  state: TabsState = emptyTabs();
  private listeners = new Set<(s: TabsState) => void>();

  subscribe(l: (s: TabsState) => void): () => void {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  }

  private set(state: TabsState): void {
    this.state = state;
    for (const l of this.listeners) l(state);
  }

  load(saved: unknown, options?: RestoreOptions): void {
    this.set(restore(saved, options));
  }

  snapshot(): unknown {
    return snapshot(this.state);
  }

  /** Opens a chat in a tab, or focuses the tab it is already in. */
  open(tab: Omit<Tab, "draft" | "scroll"> & Partial<Pick<Tab, "draft" | "scroll">>): void {
    const existing = tab.sessionId
      ? this.state.tabs.findIndex(
          (t) => t.sessionId === tab.sessionId && t.profileId === tab.profileId,
        )
      : -1;
    if (existing >= 0) {
      this.set({ ...this.state, active: existing });
      return;
    }
    if (this.state.tabs.length >= MAX_TABS) return;
    const next: Tab = { draft: "", scroll: 0, ...tab };
    this.set({ tabs: [...this.state.tabs, next], active: this.state.tabs.length });
  }

  activate(index: number): void {
    if (index >= 0 && index < this.state.tabs.length) this.set({ ...this.state, active: index });
  }

  close(index: number): void {
    if (index < 0 || index >= this.state.tabs.length) return;
    const tabs = this.state.tabs.filter((_, i) => i !== index);
    const active =
      tabs.length === 0
        ? -1
        : index < this.state.active
          ? this.state.active - 1
          : Math.min(this.state.active, tabs.length - 1);
    this.set({ tabs, active });
  }

  private patch(index: number, change: Partial<Tab>): void {
    if (!this.state.tabs[index]) return;
    this.set({
      ...this.state,
      tabs: this.state.tabs.map((t, i) => (i === index ? { ...t, ...change } : t)),
    });
  }

  setDraft(index: number, draft: string): void {
    this.patch(index, { draft });
  }

  setScroll(index: number, scroll: number): void {
    this.patch(index, { scroll });
  }

  /** The chat got a session id (its first message started it). */
  attachSession(index: number, sessionId: string, title?: string): void {
    this.patch(index, title ? { sessionId, title } : { sessionId });
  }
}
