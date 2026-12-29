// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The chat view's state and its calls to the sidecar (FR-3 to FR-7, FR-12). */

import {
  ASK_TAKE_METHOD,
  type Ask,
  type ChatDraft,
  type ChatEvent,
  type ChatHost,
  type ChatStateEvent,
  type CommandId,
  DRAFT_METHOD,
  ErrorCodes,
  HANDOFF_METHODS,
  type HandoffSent,
  MODE_METHOD,
  type PermissionAnswer,
  type ProfileStatusEvent,
  type ProfilesList,
  type RunState,
  type SessionsList,
  type SlashCommand,
  type Surface,
  type UserMessage,
} from "@srctool/farmhand-protocol";
import { type Graft, insideRoot } from "@srctool/farmhand-shared";
import { closedFind, findMatches, step } from "./find.js";
import { askText, buildMessage } from "./prompt.js";
import type { Blocker, ViewState } from "./render.js";
import { apply, emptyTranscript, markAnswered, pendingPermission, replay } from "./transcript.js";

/** The method the permission card calls (`PermissionParams` in the protocol package; decided in #65). */
export const PERMISSION_METHOD = "farmhand.chat.permission";

export interface Options {
  host: ChatHost;
  root: string;
  profileId: string;
  profileName: string;
  /** The command that signs a profile in, for F9. */
  signInCommand: string;
  title?: string;
  /** The open project, whose name labels its folder. */
  project?: { root: string; name: string };
  graft?: Graft;
  /** How long typing settles before the draft is kept, in ms. */
  draftDelay?: number;
  /** The projects open in this field, for a handoff (FR-29). */
  projects?: () => Promise<{ id: string; name: string; root: string }[]>;
  /** Which of the two surfaces this view is (FR-26). */
  surface?: Surface;
  /** Croft's moves between the workbench and the companion. */
  modes?: { show(): Promise<unknown>; hide(): Promise<unknown> };
}

/**
 * `dock` shows the companion beside the sprout focused before this one and keeps it there as the
 * focus moves; `openWorkbench` closes it and focuses Farmhand (srctool/croft#314).
 */
export function companionModes(croft: {
  request(method: string, params: unknown): Promise<unknown>;
}): NonNullable<Options["modes"]> {
  return {
    show: () => croft.request("companions.dock", { viewId: "chat" }),
    hide: () => croft.request("companions.openWorkbench", { viewId: "chat" }),
  };
}

/** The tools whose row can show a diff. */
const EDIT_TOOLS = new Set(["Edit", "Write", "MultiEdit", "NotebookEdit"]);

/** What a chat's folder is called: the project's name when the folder is the project's. */
function folderLabel(o: Pick<Options, "project">, root: string): string {
  return o.project?.root === root ? o.project.name : root;
}

/** The terminal command that signs a profile in (F9). */
export function signInCommandFor(folder: string | null | undefined): string {
  return folder ? `CLAUDE_CONFIG_DIR=${folder} claude` : "claude";
}

/** One row of the host's quick pick. */
export interface PickItem {
  id: string;
  label: string;
}

interface RpcError {
  data?: { code?: string };
  code?: string;
  message?: string;
}

function errorCode(e: unknown): string | undefined {
  const x = e as RpcError;
  return x?.data?.code ?? x?.code;
}

export class ChatController {
  state: ViewState;
  chatId: string | null = null;
  /** The Claude Code session of this chat; with no `chatId` yet, the one a message resumes. */
  private get sessionId(): string | null {
    return this.state.current ?? null;
  }
  private set sessionId(id: string | null) {
    if (id !== this.sessionId) this.set({ current: id });
  }
  private keeping: ReturnType<typeof setTimeout> | null = null;
  /** Counts chats shown here, so an answer for one that was left does not take over the next. */
  private generation = 0;
  /** Set while the profile of a newly shown chat is read; a send waits for it. */
  private switching: Promise<void> | null = null;
  private listeners = new Set<(s: ViewState) => void>();
  /** The open project, once Graft was found; `null` means no diffs here. */
  private graftProject: Promise<{ id: string; root: string } | null> | null = null;
  private o: Options;
  private knownPaths = new Set<string>();
  /** What the page should focus after the next paint: set by a command, taken by `mount`. */
  focusRequest: "prompt" | "find" | null = null;
  /** Where the page should scroll after the next paint: set on taking over, taken by `mount`. */
  scrollRequest: number | null = null;
  /** How far the page is scrolled now; `mount` sets it. */
  scroll: () => number = () => 0;
  /** The message last sent, kept so a turn that failed for want of a sign-in can be sent again. */
  private lastMessage: UserMessage | null = null;
  /** Set while the chat is paused for a sign-in: the next sign-in sends `lastMessage` again. */
  private resendOnSignIn = false;

  constructor(o: Options) {
    this.o = o;
    this.state = {
      title: o.title ?? "New chat",
      run: "none",
      transcript: emptyTranscript(),
      blocker: null,
      exited: null,
      loading: false,
      expanded: new Set(),
      showAll: new Set(),
      draft: "",
      pin: { profile: o.profileName, folder: folderLabel(o, o.root) },
      find: closedFind(),
      attachments: [],
      commands: [],
      attachError: null,
      ...(o.surface ? { surface: o.surface } : {}),
      chats: [],
      current: null,
      modeError: null,
      handoff: null,
      handoffNotice: null,
    };
  }

  subscribe(l: (s: ViewState) => void): () => void {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  }

  private set(change: Partial<ViewState>): void {
    this.state = { ...this.state, ...change };
    for (const l of this.listeners) l(this.state);
    if ("draft" in change || "attachments" in change) this.keepDraft();
  }

  /** FR-26: gives the sidecar what the other mode's view needs to carry on. */
  private keepDraft(): void {
    if (this.keeping) clearTimeout(this.keeping);
    this.keeping = setTimeout(() => void this.saveDraft(), this.o.draftDelay ?? 300);
  }

  private async saveDraft(): Promise<void> {
    if (this.keeping) clearTimeout(this.keeping);
    this.keeping = null;
    const save: ChatDraft = {
      chatId: this.chatId,
      sessionId: this.sessionId,
      profileId: this.o.profileId,
      profileName: this.o.profileName,
      signInCommand: this.o.signInCommand,
      root: this.o.root,
      text: this.state.draft,
      attachments: this.state.attachments ?? [],
      surface: this.o.surface ?? "workbench",
      scroll: Math.max(0, Math.round(this.scroll())),
    };
    // Only the handover depends on it: a failed save must not disturb the chat.
    await this.o.host.call(DRAFT_METHOD, { save }).catch(() => undefined);
  }

  private async keptDraft(): Promise<ChatDraft | null> {
    try {
      return (await this.o.host.call<{ draft: ChatDraft | null }>(DRAFT_METHOD, {})).draft;
    } catch {
      return null;
    }
  }

  /** FR-26: a new view starts where the last one stopped, unless the user was faster. */
  async takeDraft(): Promise<void> {
    const kept = await this.keptDraft();
    if (!kept || this.chatId || this.sessionId || this.state.draft) return;
    if (!kept.sessionId && !kept.text && kept.attachments.length === 0) return;
    await this.adopt(kept);
  }

  /** FR-26: this view is in use again, so it carries on from the other one, if that one moved on. */
  async takeOver(): Promise<void> {
    const kept = await this.keptDraft();
    if (!kept || kept.surface === (this.o.surface ?? "workbench")) return;
    await this.adopt(kept);
  }

  private async adopt(kept: ChatDraft): Promise<void> {
    // A chat is pinned to its profile and folder, whatever this view was opened with.
    const { profileId, profileName, signInCommand, root } = kept;
    this.o = { ...this.o, profileId, profileName, signInCommand, root };
    if (!kept.sessionId) this.reset();
    else if (kept.sessionId !== this.sessionId) await this.open({ sessionId: kept.sessionId });
    this.chatId = kept.chatId;
    this.scrollRequest = kept.scroll;
    this.set({
      pin: { profile: profileName, folder: folderLabel(this.o, root) },
      draft: kept.text,
      attachments: kept.attachments,
    });
    await this.readRunState();
  }

  /** A chat taken over while Claude Code works has no state event yet: the sidecar says. */
  private async readRunState(): Promise<void> {
    if (!this.chatId) return;
    try {
      const { chats } = await this.o.host.call<{ chats: { chatId: string; state: RunState }[] }>(
        "farmhand.chat.running",
        {},
      );
      const mine = chats.find((c) => c.chatId === this.chatId);
      if (mine) this.set({ run: mine.state });
    } catch {
      // The next state event says it.
    }
  }

  /** FR-26: the button and ⌥⌘I. The draft goes first, so the other view finds it. */
  async switchMode(): Promise<void> {
    const modes = this.o.modes;
    if (!modes) return;
    await this.saveDraft();
    const toCompanion = this.o.surface !== "companion";
    try {
      await (toCompanion ? modes.show() : modes.hide());
      this.set({ modeError: null });
      await this.o.host.call(MODE_METHOD, { mode: toCompanion ? "companion" : "workbench" });
    } catch {
      this.set({ modeError: "This Croft can't show the companion yet. Update Croft." });
    }
  }

  /** FR-29: the panel, with the files this chat wrote and where they can go. */
  async openHandoff(): Promise<void> {
    if (!this.o.projects) return;
    if (!this.chatId) {
      this.set({ handoffNotice: "Send a message in this chat first, then hand off." });
      return;
    }
    try {
      const [projects, { profiles }, { files }] = await Promise.all([
        this.o.projects(),
        this.o.host.call<ProfilesList>("farmhand.profiles.list", {}),
        this.o.host.call<{ files: { path: string }[] }>("farmhand.chat.outputs", {
          chatId: this.chatId,
        }),
      ]);
      const targets = projects.flatMap((p) =>
        profiles.map((q) => ({ label: `${p.name} · ${q.name}`, profileId: q.id, root: p.root })),
      );
      this.set({
        handoffNotice: null,
        handoff: {
          files: files.map((f) => f.path).join("\n"),
          note: "",
          destination: "",
          targets,
          target: 0,
          busy: false,
          error: targets.length ? null : "No project is open to hand off to.",
        },
      });
    } catch (e) {
      this.set({ handoffNotice: (e as RpcError).message ?? "The handoff did not open." });
    }
  }

  /** Keeps what is typed in the panel, without a repaint under the caret. */
  editHandoff(field: "files" | "note" | "destination" | "target", value: string): void {
    const panel = this.state.handoff;
    if (!panel) return;
    if (field === "target") panel.target = Number(value);
    else panel[field] = value;
  }

  closeHandoff(): void {
    this.set({ handoff: null });
  }

  async sendHandoff(): Promise<void> {
    const panel = this.state.handoff;
    const target = panel?.targets[panel.target];
    if (!panel || panel.busy || !target || !this.chatId) return;
    this.set({ handoff: { ...panel, busy: true, error: null } });
    try {
      const { handoffId } = await this.o.host.call<{ handoffId: string }>(HANDOFF_METHODS.prepare, {
        fromChatId: this.chatId,
        files: panel.files
          .split("\n")
          .map((f) => f.trim())
          .filter(Boolean),
        note: panel.note,
      });
      const sent = await this.o.host.call<HandoffSent>(HANDOFF_METHODS.send, {
        handoffId,
        destination: panel.destination,
        to: { profileId: target.profileId, root: target.root },
      });
      const where = sent.copied.length ? `: ${sent.copied.join(", ")}` : "";
      this.set({ handoff: null, handoffNotice: `Handed off to ${target.label}${where}` });
    } catch (e) {
      const error = (e as RpcError).message ?? "The handoff failed.";
      this.set({ handoff: { ...panel, busy: false, error } });
    }
  }

  /** The companion's chat picker: this project's chats of the chat's profile. */
  async loadChats(): Promise<void> {
    try {
      const { sessions } = await this.o.host.call<SessionsList>("farmhand.sessions.list", {
        root: this.o.root,
        profileId: this.o.profileId,
      });
      this.set({ chats: sessions.map((s) => ({ id: s.id, label: s.title })) });
    } catch {
      // The picker keeps what it had; "New chat" always works.
    }
  }

  setDraft(draft: string): void {
    this.set({ draft });
  }

  /** Loads the `/` list: Claude Code's own once the chat runs, else the profile's and project's folders. */
  async loadCommands(): Promise<void> {
    try {
      const got = await this.o.host.call<{ commands: SlashCommand[] }>("farmhand.chat.commands", {
        chatId: this.chatId ?? undefined,
        root: this.o.root,
        profileId: this.o.profileId,
      });
      this.set({ commands: got.commands });
    } catch {
      // No list is not an error: the prompt works without the menu.
    }
  }

  /** Picks a command from the `/` menu: the prompt becomes `/name ` and is ready for arguments. */
  pickCommand(name: string): void {
    this.set({ draft: `/${name} ` });
  }

  /** A pasted or dropped image, as base64: saved by the sidecar, then attached by its path. */
  async attachImage(base64: string): Promise<void> {
    try {
      const saved = await this.o.host.call<{ path: string }>("farmhand.chat.attach", {
        data: base64,
      });
      this.set({
        attachments: [...(this.state.attachments ?? []), { kind: "image", path: saved.path }],
        attachError: null,
      });
    } catch (e) {
      this.set({ attachError: (e as RpcError).message ?? "The image could not be attached." });
    }
  }

  /** A file chosen with the file picker: sent as an `@path`, like a mention. */
  attachFile(path: string): void {
    this.set({
      attachments: [...(this.state.attachments ?? []), { kind: "file", path }],
      attachError: null,
    });
  }

  removeAttachment(index: number): void {
    this.set({ attachments: (this.state.attachments ?? []).filter((_, i) => i !== index) });
  }

  /** Paths the user may mention: what the @ picker has offered. */
  offerPaths(paths: string[]): void {
    this.knownPaths = new Set(paths);
  }

  /** Leaves the chat shown; it keeps running in the sidecar. */
  private reset(): number {
    this.generation += 1;
    this.chatId = null;
    this.sessionId = null;
    this.lastMessage = null;
    this.resendOnSignIn = false;
    this.set({
      title: this.o.title ?? "New chat",
      run: "none",
      transcript: emptyTranscript(),
      blocker: null,
      exited: null,
      loading: false,
      expanded: new Set(),
      showAll: new Set(),
      diffs: new Map(),
      attachError: null,
      signingIn: null,
      find: closedFind(),
    });
    return this.generation;
  }

  /** Takes on a profile: `null` is the one the switcher shows. A chat keeps it from then on. */
  private useProfile(id: string | null): Promise<void> {
    const read = async () => {
      try {
        const { profiles, current } = await this.o.host.call<ProfilesList>(
          "farmhand.profiles.list",
          {},
        );
        const profile = profiles.find((p) => p.id === (id ?? current));
        if (!profile) return;
        this.o = {
          ...this.o,
          profileId: profile.id,
          profileName: profile.name,
          signInCommand: signInCommandFor(profile.folder),
        };
        this.set({ pin: { profile: profile.name, folder: folderLabel(this.o, this.o.root) } });
      } catch {
        // The profile already in use stays; sending still says what is wrong.
      }
    };
    const done = read().finally(() => {
      if (this.switching === done) this.switching = null;
    });
    this.switching = done;
    return done;
  }

  /**
   * Puts the code another sprout referred to into the prompt. It is never sent: the user does.
   * The sidecar gives each reference out once, to the view that asks.
   */
  async takeAsks(): Promise<void> {
    let asks: Ask[];
    try {
      ({ asks = [] } = await this.o.host.call<{ asks?: Ask[] }>(ASK_TAKE_METHOD, {}));
    } catch {
      return;
    }
    for (const ask of asks) this.addAsk(ask);
  }

  private addAsk(ask: Ask): void {
    const bare = (root: string) => root.replace(/\/+$/, "");
    if (bare(ask.root) !== bare(this.o.root)) {
      // A chat stays in its folder, so code from another project starts a new one there. What was
      // typed goes along: it is the user's, and dropping it would lose it.
      const { draft, attachments } = this.state;
      this.o = { ...this.o, root: ask.root };
      this.reset();
      this.set({ draft, attachments: attachments ?? [] });
    }
    const typed = this.state.draft.trimEnd();
    this.focusRequest = "prompt";
    this.set({ draft: `${typed}${typed ? "\n\n" : ""}${askText(ask)}\n\n` });
  }

  /** FR-24 New Chat: an empty chat on the profile now shown. */
  async newChat(): Promise<void> {
    this.reset();
    this.set({ draft: "", attachments: [] });
    this.focusRequest = "prompt";
    await this.useProfile(null);
  }

  /** FR-24 Resume a Chat…: picks one of this project's chats of the profile shown. */
  async pickChat(pick: (items: PickItem[]) => Promise<string | null>): Promise<void> {
    await this.useProfile(null);
    const { sessions } = await this.o.host.call<SessionsList>("farmhand.sessions.list", {
      root: this.o.root,
      profileId: this.o.profileId,
    });
    const id = await pick(sessions.map((s) => ({ id: s.id, label: s.title })));
    if (id) await this.open({ sessionId: id });
  }

  /**
   * Opens an existing session: shows its past events while they load. `profileId` says whose it is
   * (`null`: the profile shown); left out, the chat's profile is already set.
   */
  async open(chatKey: { sessionId: string; profileId?: string | null }): Promise<void> {
    const shown = this.reset();
    this.sessionId = chatKey.sessionId;
    this.set({ loading: true });
    if (chatKey.profileId !== undefined) await this.useProfile(chatKey.profileId);
    try {
      const got = await this.o.host.call<{ events: ChatEvent[]; total: number }>(
        "farmhand.sessions.get",
        {
          profileId: this.o.profileId,
          id: chatKey.sessionId,
        },
      );
      if (shown !== this.generation) return;
      this.set({ transcript: replay(got.events), loading: false, diffs: new Map() });
      void this.markDiffs();
      this.keepDraft();
    } catch (e) {
      if (shown !== this.generation) return;
      this.set({ loading: false, blocker: this.blockerFor(e) });
    }
  }

  /** Sends the draft: starts the chat on the first message, otherwise continues it. */
  async send(): Promise<void> {
    const message = buildMessage(this.state.draft, this.knownPaths, this.state.attachments ?? []);
    if (!message) return;
    this.set({ draft: "", attachments: [], attachError: null, exited: null, blocker: null });
    await this.deliver(message);
  }

  private async deliver(message: UserMessage): Promise<void> {
    const shown = this.generation;
    if (this.switching) await this.switching;
    if (shown !== this.generation) return;
    this.lastMessage = message;
    try {
      if (this.chatId === null && this.sessionId !== null) {
        const sent = await this.o.host.call<{ chatId: string }>("farmhand.chat.send", {
          sessionId: this.sessionId,
          root: this.o.root,
          profileId: this.o.profileId,
          message,
        });
        if (shown !== this.generation) return;
        this.chatId = sent.chatId;
      } else if (this.chatId === null) {
        const started = await this.o.host.call<{ chatId: string; sessionId: string }>(
          "farmhand.chat.start",
          {
            root: this.o.root,
            profileId: this.o.profileId,
            message,
          },
        );
        if (shown !== this.generation) return;
        this.chatId = started.chatId;
        this.sessionId = started.sessionId;
      } else {
        await this.o.host.call("farmhand.chat.send", { chatId: this.chatId, message });
      }
      this.keepDraft();
    } catch (e) {
      if (shown !== this.generation) return;
      // Keep what the user wrote: a refused send must not lose the message.
      // A refused image says why (too big, not an image) and stays removable.
      const blocker = this.blockerFor(e);
      this.resendOnSignIn = blocker?.code === ErrorCodes.signedOut;
      this.set({
        draft: message.text,
        attachments: message.attachments,
        attachError:
          errorCode(e) === ErrorCodes.messageUnsupported ? ((e as RpcError).message ?? null) : null,
        blocker,
        run: "idle",
      });
    }
  }

  /**
   * The profile's sign-in changed (`srctool.farmhand.profile.status`, FR-37). Signed out: this chat is
   * paused, kept as it is. Signed in again: the pause ends and the message that did not get an
   * answer is sent again, with no restart. Other profiles' events are not this chat's.
   */
  async onProfileStatus(e: ProfileStatusEvent): Promise<void> {
    if (e.profileId !== this.o.profileId) return;
    if (e.signInFailed) {
      this.set({ signingIn: "failed" });
    } else if (!e.signedIn) {
      // A turn that was running when the sign-in failed has no answer: it is the one to resend.
      this.resendOnSignIn = this.resendOnSignIn || this.lastMessage !== null;
      this.set({
        blocker: this.blockerFor({ data: { code: ErrorCodes.signedOut } }),
        signingIn: null,
      });
    } else {
      this.set({ blocker: null, signingIn: null });
      const message = this.lastMessage;
      if (this.resendOnSignIn && message) {
        this.resendOnSignIn = false;
        // The draft holds the same text when the send was refused: it is sent now, not twice.
        if (this.state.draft === message.text) this.set({ draft: "" });
        await this.deliver(message);
      }
    }
  }

  /** "Sign in again": Claude Code's own login opens in the browser; the answer is the status event. */
  async signInAgain(): Promise<void> {
    this.set({ signingIn: "waiting" });
    try {
      await this.o.host.call("farmhand.profiles.signIn", { id: this.o.profileId });
    } catch {
      this.set({ signingIn: "failed" });
    }
  }

  async stop(): Promise<void> {
    if (this.chatId) await this.o.host.call("farmhand.chat.stop", { chatId: this.chatId });
  }

  /** An event from the sidecar for this chat. */
  onEvent(e: ChatEvent): void {
    this.set({ transcript: apply(this.state.transcript, e) });
    if (e.kind === "toolResult") void this.markDiffs();
  }

  /** FR-18: gives each finished edit row its counts and **Open diff**, when Graft is there. */
  async markDiffs(): Promise<void> {
    const graft = this.o.graft;
    if (!graft) return;
    const rows = this.state.transcript.entries.flatMap((e) => {
      if (e.type !== "tool" || !EDIT_TOOLS.has(e.name) || !e.result?.ok) return [];
      const input = e.input as { file_path?: unknown; notebook_path?: unknown } | null;
      const path = input?.file_path ?? input?.notebook_path;
      return typeof path === "string" && !this.state.diffs?.has(e.id) ? [{ id: e.id, path }] : [];
    });
    if (rows.length === 0) return;
    try {
      this.graftProject ??= graft.available().then((there) => (there ? graft.project() : null));
      const project = await this.graftProject;
      if (!project) return;
      for (const row of rows) {
        const file = insideRoot(project.root, row.path);
        if (!file) continue;
        const lines = await graft.lines(project.id, file).catch(() => null);
        const diffs = new Map(this.state.diffs);
        diffs.set(row.id, { file, adds: lines?.adds ?? null, dels: lines?.dels ?? null });
        this.set({ diffs });
      }
    } catch {
      // Graft is a help, not a need: the rows stay as they are.
      this.graftProject = null;
    }
  }

  async openDiff(id: string): Promise<void> {
    const row = this.state.diffs?.get(id);
    const project = await this.graftProject;
    if (!row || !project || !this.o.graft) return;
    try {
      const opened = await this.o.graft.openDiff(project.id, row.file);
      this.set({ diffError: opened ? null : "Nothing could open that diff." });
    } catch (e) {
      this.set({ diffError: (e as RpcError).message ?? "The diff could not be opened." });
    }
  }

  onState(s: ChatStateEvent): void {
    if (this.chatId !== null && s.chatId !== this.chatId) return;
    const run: RunState = s.state;
    const exited = run === "exited" ? { stderrTail: s.stderrTail ?? [] } : null;
    this.set({ run, exited });
  }

  /** Answers the open permission card: Enter allows once, Esc denies (UI spec). */
  async answer(answer: PermissionAnswer): Promise<void> {
    const card = pendingPermission(this.state.transcript);
    if (!card || !this.chatId) return;
    // The card closes at once; a failed call is shown by the next state event, not by a reopened card.
    this.set({ transcript: markAnswered(this.state.transcript, card.requestId) });
    await this.o.host.call(PERMISSION_METHOD, {
      chatId: this.chatId,
      requestId: card.requestId,
      answer,
    });
  }

  /**
   * A command the host ran (menu or key). The ones about the window (new chat, the panel) are the
   * shell's; these are the chat's own. Returns whether it was handled here.
   */
  command(id: CommandId): boolean {
    switch (id) {
      case "farmhand.newChat":
        void this.newChat();
        return true;
      case "farmhand.stop":
        void this.stop();
        return true;
      case "farmhand.focusPrompt":
        this.focusRequest = "prompt";
        this.set({});
        return true;
      case "farmhand.findInChat":
        this.focusRequest = "find";
        this.openFind();
        return true;
      default:
        return false;
    }
  }

  /** `↑` in an empty prompt: puts the last message you sent back to edit (UI spec › Keys). */
  editLast(): boolean {
    if (this.state.draft !== "") return false;
    const last = [...this.state.transcript.entries].reverse().find((e) => e.type === "user");
    if (last?.type !== "user") return false;
    this.focusRequest = "prompt";
    this.set({ draft: last.text });
    return true;
  }

  /** `⌘F`: opens the find bar (it keeps the last words), or closes it when it is open. */
  openFind(): void {
    this.set({ find: { ...this.state.find, open: true } });
  }

  closeFind(): void {
    this.set({ find: { ...this.state.find, open: false } });
  }

  setFind(query: string): void {
    this.set({ find: { open: true, query, current: 0 } });
  }

  /** Enter and Shift+Enter in the find box, and the arrows: the next or previous match, wrapping. */
  moveFind(direction: 1 | -1): void {
    const count = findMatches(this.state.transcript, this.state.find.query).length;
    this.set({
      find: { ...this.state.find, current: step(this.state.find.current, count, direction) },
    });
  }

  toggleTool(id: string): void {
    const next = new Set(this.state.expanded);
    if (!next.delete(id)) next.add(id);
    this.set({ expanded: next });
  }

  showAll(id: string): void {
    this.set({ showAll: new Set(this.state.showAll).add(id) });
  }

  /** "Check again" and "Resume" both retry the last blocked step. */
  async checkAgain(): Promise<void> {
    this.set({ blocker: null });
    try {
      await this.o.host.call("farmhand.check", {});
    } catch (e) {
      this.set({ blocker: this.blockerFor(e) });
    }
  }

  private blockerFor(e: unknown): Blocker | null {
    switch (errorCode(e)) {
      case ErrorCodes.claudeNotFound:
        return { code: ErrorCodes.claudeNotFound };
      case ErrorCodes.claudeTooOld:
        return { code: ErrorCodes.claudeTooOld };
      case ErrorCodes.signedOut:
        return {
          code: ErrorCodes.signedOut,
          profile: this.o.profileName,
          command: this.o.signInCommand,
        };
      case ErrorCodes.profileFolderMissing:
        return { code: ErrorCodes.profileFolderMissing, folder: "" };
      default:
        return null;
    }
  }
}
