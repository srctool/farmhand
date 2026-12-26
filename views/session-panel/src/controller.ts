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
  type SetTendParams,
  TendMethods,
  type TendSettings,
} from "@srctool/farmhand-protocol";
import { type Graft, insideRoot } from "@srctool/farmhand-shared";

/** One section loads on its own: a failure shows in that section only. */
export type Section<T> =
  { status: "loading" } | { status: "ready"; value: T } | { status: "error"; message: string };

/** A file the chat wrote (FR-18). */
export interface OutputFile {
  path: string;
  created: boolean;
  adds: number | null;
  dels: number | null;
  /** The path inside the open project when Graft can show it, else `null`. */
  inProject: string | null;
}

/** The most files asked of Graft at once per load; the rest are listed without counts. */
const COUNTED = 50;

export interface PanelState {
  chatId: string | null;
  folders: Section<ChatFolders>;
  outputs: Section<OutputFile[]>;
  /** Whether Graft answers, so names open diffs and the review button shows. */
  graft: boolean;
  /** FR-23's switches; `null` until the sidecar has answered. */
  tend: TendSettings | null;
  /** Why the last diff or file did not open. */
  openError: string | null;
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
    outputs: loading,
    graft: false,
    tend: null,
    openError: null,
    context: loading,
    connectors: loading,
    compacting: false,
    folderError: null,
  };
  private project: string | null = null;
  private listeners = new Set<(s: PanelState) => void>();
  /** Guards against an older, slower load overwriting the data of a newer chat. */
  private generation = 0;

  constructor(
    private readonly host: Host,
    private readonly graft: Graft | null = null,
  ) {}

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
      outputs: loading,
      openError: null,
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
      this.loadOutputs(chatId, gen),
      load<ChatFolders>(PanelMethods.folders, "folders", (r) => r),
      load<ChatContext>(PanelMethods.context, "context", (r) => r),
      load<Connector[]>(
        PanelMethods.connectors,
        "connectors",
        (r: ChatConnectors) => r.servers as never,
      ),
    ]);
  }

  /** FR-18: the list first, then Graft's line counts; without Graft it is just the list. */
  private async loadOutputs(chatId: string, gen: number): Promise<void> {
    let files: OutputFile[];
    try {
      const r = await this.host.call<{ files: { path: string; created: boolean }[] }>(
        PanelMethods.outputs,
        { chatId },
      );
      files = r.files.map((f) => ({
        path: f.path,
        created: f.created,
        adds: null,
        dels: null,
        inProject: null,
      }));
    } catch (e) {
      if (gen === this.generation) this.set({ outputs: { status: "error", message: message(e) } });
      return;
    }
    if (gen !== this.generation) return;
    this.set({ outputs: { status: "ready", value: files } });
    const graft = this.graft;
    if (!graft || files.length === 0) return;
    try {
      const project = await graft.project();
      if (!project || gen !== this.generation) return;
      this.project = project.id;
      const listed = files.map((f) => ({ ...f, inProject: insideRoot(project.root, f.path) }));
      this.set({ outputs: { status: "ready", value: listed } });
      const up = await graft.available();
      if (gen !== this.generation) return;
      this.set({ graft: up });
      if (!up) return;
      const counted = await Promise.all(
        listed.map(async (f, i) => {
          const lines =
            f.inProject && i < COUNTED
              ? await graft.lines(project.id, f.inProject).catch(() => null)
              : null;
          return { ...f, adds: lines?.adds ?? null, dels: lines?.dels ?? null };
        }),
      );
      if (gen === this.generation) this.set({ outputs: { status: "ready", value: counted } });
    } catch {
      // Graft is a help, not a need: the plain list stays.
    }
  }

  /** FR-18 "Open file in Tend". */
  async openFile(file: string): Promise<void> {
    if (!this.graft || !this.project) return;
    try {
      const opened = await this.graft.openFile(this.project, file);
      this.set({ openError: opened ? null : "Nothing could open that file." });
    } catch (e) {
      this.set({ openError: message(e) });
    }
  }

  /** FR-23: reads the two switches. */
  async loadTend(): Promise<void> {
    try {
      this.set({ tend: await this.host.call<TendSettings>(TendMethods.settings, {}) });
    } catch {
      // Without them the section is not shown; the rest of the panel is unaffected.
    }
  }

  async setTend(change: SetTendParams): Promise<void> {
    try {
      this.set({ tend: await this.host.call<TendSettings>(TendMethods.set, change) });
    } catch {
      // Paints the saved value again, so the box never claims what was not saved.
      this.set({ tend: this.state.tend });
    }
  }

  /** FR-18 "Review in Graft": every listed file of the open project, at once. */
  async reviewAll(): Promise<void> {
    const list = this.state.outputs;
    if (!this.graft || !this.project || list.status !== "ready") return;
    const files = list.value.flatMap((f) => (f.inProject ? [f.inProject] : []));
    if (files.length === 0) return;
    try {
      const opened = await this.graft.openReview(this.project, files);
      this.set({ openError: opened ? null : "Nothing could open the review." });
    } catch (e) {
      this.set({ openError: message(e) });
    }
  }

  /** FR-18: a click on a changed file opens its diff in Graft. */
  async openDiff(file: string): Promise<void> {
    if (!this.graft || !this.project) return;
    let opened = false;
    try {
      opened = await this.graft.openDiff(this.project, file);
    } catch (e) {
      this.set({ openError: message(e) });
      return;
    }
    this.set({ openError: opened ? null : "Nothing could open that diff." });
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
