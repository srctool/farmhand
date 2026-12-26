// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The session list's state and its calls to the sidecar (F2: FR-9 to FR-11, FR-20). */

import type {
  ArchivedList,
  ArchivedSession,
  Host,
  Profile,
  ProfilesList,
  SessionSummary,
  SessionsList,
} from "@srctool/farmhand-protocol";
import { filterByTitle } from "./model.js";

export type Status = "loading" | "ready" | "error";

export interface State {
  status: Status;
  profiles: Profile[];
  current: string;
  sessions: SessionSummary[];
  query: string;
  /** Parents whose children are folded away. */
  collapsed: ReadonlySet<string>;
  /** Why the last load failed, for the "Couldn't read chats for <profile>." row. */
  error: string | null;
  archived: ArchivedState;
  /** What the text search found for `query` (FR-11). */
  text: TextSearch;
}

export interface TextSearch {
  /** The query the ids belong to; an answer for an older query is dropped. */
  query: string;
  ids: ReadonlySet<string>;
  pending: boolean;
  /** The sidecar stopped reading chat text at its budget: older chats were checked by title only. */
  partial: boolean;
}

/** The Archived section (FR-36): closed until opened, then it searches across profiles. */
export interface ArchivedState {
  open: boolean;
  query: string;
  status: "idle" | "loading" | "ready" | "error";
  rows: ArchivedSession[];
}

export interface Options {
  host: Host;
  root: string;
  /** A profile to start on; otherwise the sidecar's current one. */
  profileId?: string;
}

export class SessionsController {
  state: State = {
    status: "loading",
    profiles: [],
    current: "",
    sessions: [],
    query: "",
    collapsed: new Set(),
    error: null,
    archived: { open: false, query: "", status: "idle", rows: [] },
    text: { query: "", ids: new Set(), pending: false, partial: false },
  };
  private textGeneration = 0;
  private archivedGeneration = 0;
  private listeners = new Set<(s: State) => void>();
  private readonly host: Host;
  private readonly root: string;
  /** Guards against an older, slower load overwriting a newer one. */
  private generation = 0;

  constructor(options: Options) {
    this.host = options.host;
    this.root = options.root;
    if (options.profileId) this.state.current = options.profileId;
  }

  subscribe(listener: (s: State) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private set(change: Partial<State>): void {
    this.state = { ...this.state, ...change };
    for (const l of this.listeners) l(this.state);
  }

  /** Sessions that match the title search. */
  visible(): SessionSummary[] {
    return filterByTitle(this.state.sessions, this.state.query, this.state.text.ids);
  }

  /** (Re)loads profiles and the current profile's sessions. */
  async load(): Promise<void> {
    const generation = ++this.generation;
    this.set({ status: "loading", error: null });
    try {
      const profiles = await this.host.call<ProfilesList>("farmhand.profiles.list", {});
      if (generation !== this.generation) return;
      const current = this.state.current || profiles.current;
      this.set({ profiles: profiles.profiles, current });
      const list = await this.host.call<SessionsList>("farmhand.sessions.list", {
        root: this.root,
        profileId: current,
      });
      if (generation !== this.generation) return;
      this.set({ status: "ready", sessions: list.sessions });
    } catch (e) {
      if (generation !== this.generation) return;
      this.set({ status: "error", error: e instanceof Error ? e.message : String(e) });
    }
  }

  toggleChildren(id: string): void {
    const next = new Set(this.state.collapsed);
    if (!next.delete(id)) next.add(id);
    this.set({ collapsed: next });
  }

  /** Titles filter at once; the text of the chats is asked from the sidecar after (FR-11). */
  setQuery(query: string): void {
    this.set({ query, text: { query, ids: new Set(), pending: false, partial: false } });
  }

  /** Asks the sidecar which chats hold the words in their text. Call it a moment after typing stops. */
  async searchText(): Promise<void> {
    const { query, current } = this.state;
    const generation = ++this.textGeneration;
    if (query.trim() === "") {
      this.set({ text: { query, ids: new Set(), pending: false, partial: false } });
      return;
    }
    this.set({ text: { query, ids: new Set(), pending: true, partial: false } });
    try {
      const r = await this.host.call<SessionsList>("farmhand.sessions.list", {
        root: this.root,
        profileId: current,
        query,
      });
      if (generation !== this.textGeneration) return;
      this.set({
        text: {
          query,
          ids: new Set(r.sessions.map((s) => s.id)),
          pending: false,
          partial: r.partial === true,
        },
      });
    } catch {
      // The titles still filter; only the text search is missing.
      if (generation === this.textGeneration)
        this.set({ text: { query, ids: new Set(), pending: false, partial: false } });
    }
  }

  /** FR-20: switch profile from the list; a running chat keeps its own profile. */
  async switchProfile(id: string): Promise<void> {
    // The same profile again: its name, or the others, may have changed (the Profiles menu).
    if (id === this.state.current) return this.load();
    await this.host.call("farmhand.profiles.switch", { id });
    this.state = { ...this.state, current: id };
    await this.load();
  }

  async rename(id: string, title: string): Promise<void> {
    const clean = title.trim();
    if (!clean) return;
    await this.host.call("farmhand.sessions.rename", { id, title: clean });
    this.set({
      sessions: this.state.sessions.map((s) => (s.id === id ? { ...s, title: clean } : s)),
    });
  }

  async pin(id: string, pinned: boolean): Promise<void> {
    await this.host.call("farmhand.sessions.pin", { id, pinned });
    this.set({ sessions: this.state.sessions.map((s) => (s.id === id ? { ...s, pinned } : s)) });
  }

  /** Opens or closes the Archived section; opening loads it. */
  async toggleArchived(): Promise<void> {
    const open = !this.state.archived.open;
    this.set({ archived: { ...this.state.archived, open } });
    if (open) await this.loadArchived();
  }

  /** FR-36: search by title, folder and text, across every profile. */
  async searchArchived(query: string): Promise<void> {
    this.set({ archived: { ...this.state.archived, query } });
    await this.loadArchived();
  }

  async loadArchived(): Promise<void> {
    const generation = ++this.archivedGeneration;
    const { query } = this.state.archived;
    this.set({ archived: { ...this.state.archived, status: "loading" } });
    try {
      const r = await this.host.call<ArchivedList>("farmhand.sessions.archived", {
        query: query.trim() || undefined,
      });
      if (generation === this.archivedGeneration)
        this.set({ archived: { ...this.state.archived, status: "ready", rows: r.sessions } });
    } catch {
      if (generation === this.archivedGeneration)
        this.set({ archived: { ...this.state.archived, status: "error", rows: [] } });
    }
  }

  /** Archives a session of the list, or brings an archived one back. Desktop's own are left alone. */
  async archive(id: string, archived: boolean): Promise<void> {
    await this.host.call("farmhand.sessions.archive", { id, archived });
    if (archived) this.set({ sessions: this.state.sessions.filter((s) => s.id !== id) });
    await this.onChanged();
    if (this.state.archived.open) await this.loadArchived();
  }

  /**
   * A chat started, waited, finished or stopped (`srctool.farmhand.chat.state`): marks the rows again from
   * the sidecar's live chats (FR-14). A cheap in-memory call, so it is not debounced.
   */
  async onChatState(): Promise<void> {
    try {
      const live = await this.host.call<{
        chats: Array<{ sessionId: string; state: "running" | "waiting" }>;
      }>("farmhand.chat.running", {});
      const byId = new Map(live.chats.map((c) => [c.sessionId, c.state]));
      this.set({
        sessions: this.state.sessions.map((s) => {
          const state = byId.get(s.id) ?? "idle";
          return s.state === state ? s : { ...s, state };
        }),
      });
    } catch {
      // The marks stay as they were; the next event or reload corrects them.
    }
  }

  /**
   * A profile's sign-in changed (`srctool.farmhand.profile.status`, FR-37): the "Signed out" badge in the
   * profile menu follows. The other profiles keep what they show.
   */
  onProfileStatus(e: { profileId: string; signedIn: boolean; signInFailed?: boolean }): void {
    if (e.signInFailed) return;
    this.set({
      profiles: this.state.profiles.map((p) =>
        p.id === e.profileId ? { ...p, signedIn: e.signedIn } : p,
      ),
    });
  }

  /** The store changed (a terminal chat, a new message): reload quietly, keeping what is shown. */
  async onChanged(): Promise<void> {
    const generation = ++this.generation;
    try {
      const list = await this.host.call<SessionsList>("farmhand.sessions.list", {
        root: this.root,
        profileId: this.state.current,
      });
      if (generation === this.generation) this.set({ status: "ready", sessions: list.sessions });
    } catch {
      // A failed background refresh keeps the last good list.
    }
  }
}
