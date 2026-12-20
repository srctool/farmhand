// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The session panel's state and calls to the sidecar (F5: FR-15 to FR-17). */

import {
  type AddedFolders,
  type ChatConnectors,
  type ChatContext,
  type ChatFolders,
  type Connector,
  type Host,
  PanelMethods,
} from "@srctool/farmhand-protocol";

/** One section loads on its own: a failure shows in that section only. */
export type Section<T> =
  { status: "loading" } | { status: "ready"; value: T } | { status: "error"; message: string };

export interface PanelState {
  chatId: string | null;
  folders: Section<ChatFolders>;
  context: Section<ChatContext>;
  connectors: Section<Connector[]>;
  /** Set while Compact runs, so it cannot be pressed twice. */
  compacting: boolean;
  /** Why the last Add folder was refused, shown under the button. */
  folderError: string | null;
}

const loading = { status: "loading" } as const;

function message(e: unknown): string {
  return e instanceof Error ? e.message : ((e as { message?: string })?.message ?? String(e));
}

export class PanelController {
  state: PanelState = {
    chatId: null,
    folders: loading,
    context: loading,
    connectors: loading,
    compacting: false,
    folderError: null,
  };
  private listeners = new Set<(s: PanelState) => void>();
  /** Guards against an older, slower load overwriting the data of a newer chat. */
  private generation = 0;

  constructor(private readonly host: Host) {}

  subscribe(l: (s: PanelState) => void): () => void {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  }

  private set(change: Partial<PanelState>): void {
    this.state = { ...this.state, ...change };
    for (const l of this.listeners) l(this.state);
  }

  /** Shows another chat (or none), then loads its sections. */
  async show(chatId: string | null): Promise<void> {
    this.generation += 1;
    this.set({
      chatId,
      folders: loading,
      context: loading,
      connectors: loading,
      compacting: false,
      folderError: null,
    });
    if (chatId) await this.refresh();
  }

  /** Reloads every section; call it when the chat goes idle or after a turn. */
  async refresh(): Promise<void> {
    const chatId = this.state.chatId;
    if (!chatId) return;
    const gen = this.generation;
    const load = async <T>(
      method: string,
      key: "folders" | "context" | "connectors",
      pick: (r: never) => T,
    ) => {
      try {
        const r = await this.host.call<never>(method, { chatId });
        if (gen === this.generation)
          this.set({ [key]: { status: "ready", value: pick(r) } } as Partial<PanelState>);
      } catch (e) {
        if (gen === this.generation)
          this.set({ [key]: { status: "error", message: message(e) } } as Partial<PanelState>);
      }
    };
    await Promise.all([
      load<ChatFolders>(PanelMethods.folders, "folders", (r) => r),
      load<ChatContext>(PanelMethods.context, "context", (r) => r),
      load<Connector[]>(
        PanelMethods.connectors,
        "connectors",
        (r: ChatConnectors) => r.servers as never,
      ),
    ]);
  }

  /** FR-16: asks Claude Code to compact; the chat shows the result and the percent is reloaded. */
  async compact(): Promise<void> {
    const chatId = this.state.chatId;
    if (!chatId || this.state.compacting) return;
    this.set({ compacting: true });
    try {
      await this.host.call(PanelMethods.compact, { chatId });
    } catch {
      // The chat shows why a turn failed; the panel only lets the user press Compact again.
    } finally {
      this.set({ compacting: false });
    }
    await this.refresh();
  }

  /** FR-15: adds a folder the user picked. A refusal is shown, never thrown. */
  async addFolder(folder: string): Promise<void> {
    const chatId = this.state.chatId;
    if (!chatId) return;
    try {
      const r = await this.host.call<AddedFolders>(PanelMethods.addFolder, { chatId, folder });
      const current = this.state.folders;
      if (current.status === "ready")
        this.set({
          folders: { status: "ready", value: { ...current.value, added: r.added } },
          folderError: null,
        });
      else await this.refresh();
    } catch (e) {
      this.set({ folderError: message(e) });
    }
  }
}
