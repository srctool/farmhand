// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The chat view's state and its calls to the sidecar (FR-3 to FR-7, FR-12). */

import {
  type ChatEvent,
  type ChatHost,
  type ChatStateEvent,
  type CommandId,
  ErrorCodes,
  type PermissionAnswer,
  type RunState,
} from "@srctool/farmhand-protocol";
import { closedFind, findMatches, step } from "./find.js";
import { buildMessage } from "./prompt.js";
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
  private listeners = new Set<(s: ViewState) => void>();
  private readonly o: Options;
  private knownPaths = new Set<string>();
  /** What the page should focus after the next paint: set by a command, taken by `mount`. */
  focusRequest: "prompt" | "find" | null = null;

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
      pin: { profile: o.profileName, folder: o.root },
      find: closedFind(),
    };
  }

  subscribe(l: (s: ViewState) => void): () => void {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  }

  private set(change: Partial<ViewState>): void {
    this.state = { ...this.state, ...change };
    for (const l of this.listeners) l(this.state);
  }

  setDraft(draft: string): void {
    this.set({ draft });
  }

  /** Paths the user may mention: what the @ picker has offered. */
  offerPaths(paths: string[]): void {
    this.knownPaths = new Set(paths);
  }

  /** Opens an existing session: shows its past events while they load. */
  async open(chatKey: { sessionId: string }): Promise<void> {
    this.set({ loading: true });
    try {
      const got = await this.o.host.call<{ events: ChatEvent[]; total: number }>(
        "farmhand.sessions.get",
        {
          profileId: this.o.profileId,
          id: chatKey.sessionId,
        },
      );
      this.set({ transcript: replay(got.events), loading: false });
    } catch (e) {
      this.set({ loading: false, blocker: this.blockerFor(e) });
    }
  }

  /** Sends the draft: starts the chat on the first message, otherwise continues it. */
  async send(): Promise<void> {
    const message = buildMessage(this.state.draft, this.knownPaths);
    if (!message) return;
    this.set({ draft: "", exited: null, blocker: null });
    try {
      if (this.chatId === null) {
        const started = await this.o.host.call<{ chatId: string; sessionId: string }>(
          "farmhand.chat.start",
          {
            root: this.o.root,
            profileId: this.o.profileId,
            message,
          },
        );
        this.chatId = started.chatId;
      } else {
        await this.o.host.call("farmhand.chat.send", { chatId: this.chatId, message });
      }
    } catch (e) {
      // Keep what the user wrote: a refused send must not lose the message.
      this.set({ draft: message.text, blocker: this.blockerFor(e), run: "idle" });
    }
  }

  async stop(): Promise<void> {
    if (this.chatId) await this.o.host.call("farmhand.chat.stop", { chatId: this.chatId });
  }

  /** An event from the sidecar for this chat. */
  onEvent(e: ChatEvent): void {
    this.set({ transcript: apply(this.state.transcript, e) });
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
