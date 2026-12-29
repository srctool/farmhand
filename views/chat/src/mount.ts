// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Puts the chat on a page: repaints on state changes and turns keys and clicks into controller calls. */

import { ChatController, type Options } from "./controller.js";
import { keyAction } from "./prompt.js";
import { render } from "./render.js";

export interface Callbacks {
  copy(text: string): void;
}

export function mount(el: HTMLElement, options: Options, callbacks: Callbacks): ChatController {
  const controller = new ChatController(options);
  controller.scroll = () => document.scrollingElement?.scrollTop ?? 0;
  const paint = () => {
    const box = el.querySelector<HTMLTextAreaElement>("textarea:not([data-handoff])");
    const focused = box === document.activeElement;
    const caret = box?.selectionStart ?? null;
    const field = (document.activeElement as HTMLElement | null)?.dataset?.["handoff"];
    el.innerHTML = render(controller.state);
    const next = el.querySelector<HTMLTextAreaElement>("textarea:not([data-handoff])");
    const find = el.querySelector<HTMLInputElement>("input[data-find]");
    const findFocused = findHadFocus;
    findHadFocus = false;
    const want = controller.focusRequest;
    controller.focusRequest = null;
    if (want === "find" && find) {
      find.focus();
      find.select();
    } else if (want === "prompt" && next) {
      next.focus();
      next.setSelectionRange(next.value.length, next.value.length);
    } else if (findFocused && find) {
      find.focus();
      find.setSelectionRange(find.value.length, find.value.length);
    } else if (focused && next) {
      next.focus();
      if (caret !== null) next.setSelectionRange(caret, caret);
    }
    if (field) el.querySelector<HTMLElement>(`[data-handoff="${field}"]`)?.focus();
    // Only once the transcript is there to scroll in.
    const top = controller.scrollRequest;
    if (top !== null && !controller.state.loading && document.scrollingElement) {
      document.scrollingElement.scrollTop = top;
      controller.scrollRequest = null;
    }
  };
  // The find box keeps focus across repaints while you type in it.
  let findHadFocus = false;
  const beforePaint = controller.subscribe(() => {
    findHadFocus = document.activeElement?.matches("input[data-find]") ?? false;
  });
  void beforePaint;
  controller.subscribe(paint);
  void controller.loadCommands();
  el.addEventListener("change", (e) => {
    if (!(e.target instanceof HTMLSelectElement) || !e.target.matches("[data-pick]")) return;
    const id = e.target.value;
    void (id ? controller.open({ sessionId: id }) : controller.newChat());
  });
  // A pasted image attaches (UI spec › Prompt box). Text pastes are left to the browser.
  el.addEventListener("paste", (e) => {
    const images = [...(e.clipboardData?.items ?? [])].filter(
      (i) => i.kind === "file" && i.type.startsWith("image/"),
    );
    if (images.length === 0) return;
    e.preventDefault();
    for (const item of images) {
      const file = item.getAsFile();
      if (file) void toBase64(file).then((data) => controller.attachImage(data));
    }
  });
  el.addEventListener("input", (e) => {
    const field = (e.target as HTMLElement).dataset["handoff"];
    if (field) {
      const { value } = e.target as HTMLInputElement;
      controller.editHandoff(field as "files" | "note" | "destination" | "target", value);
    } else if (e.target instanceof HTMLTextAreaElement) controller.setDraft(e.target.value);
    else if (e.target instanceof HTMLInputElement && e.target.matches("[data-find]"))
      controller.setFind(e.target.value);
  });
  el.addEventListener("keydown", (e) => {
    // Typing in the handoff panel is never a send or a permission answer.
    if ((e.target as HTMLElement).dataset["handoff"]) return;
    // The host binds ⌘F too; this covers a view that has focus before the host's key arrives.
    if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      controller.command("farmhand.findInChat");
    } else if (e.target instanceof HTMLInputElement && e.target.matches("[data-find]")) {
      if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        controller.moveFind(e.shiftKey ? -1 : 1);
      } else if (e.key === "Escape") {
        controller.closeFind();
        controller.focusRequest = "prompt";
      }
    } else if (e.target instanceof HTMLTextAreaElement) {
      if (e.key === "ArrowUp" && !e.shiftKey && controller.editLast()) e.preventDefault();
      else if (keyAction(e.key, e.shiftKey, e.isComposing) === "send") {
        e.preventDefault();
        void controller.send();
      }
    } else if (el.querySelector(".permission:not(.answered)")) {
      // The card owns Enter and Esc while it is open (UI spec › Permission card).
      if (e.key === "Enter") void controller.answer("allowOnce");
      else if (e.key === "Escape") void controller.answer("deny");
    }
  });
  el.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-action]") : null;
    const id = t?.dataset.id ?? "";
    switch (t?.dataset.action) {
      case "handoff":
        return void controller.openHandoff();
      case "handoff-send":
        return void controller.sendHandoff();
      case "handoff-cancel":
        return controller.closeHandoff();
      case "switch-mode":
        return void controller.switchMode();
      case "send":
        return void controller.send();
      case "stop":
        return void controller.stop();
      case "allow-once":
        return void controller.answer("allowOnce");
      case "allow-chat":
        return void controller.answer("allowChat");
      case "deny":
        return void controller.answer("deny");
      case "find-next":
        return controller.moveFind(1);
      case "find-prev":
        return controller.moveFind(-1);
      case "find-close":
        return controller.closeFind();
      case "pick-command":
        controller.pickCommand(id);
        return void el.querySelector<HTMLTextAreaElement>("textarea:not([data-handoff])")?.focus();
      case "remove-attachment":
        return controller.removeAttachment(Number(id));
      case "toggle-tool":
        return controller.toggleTool(id);
      case "show-all":
        return controller.showAll(id);
      case "sign-in-again":
        return void controller.signInAgain();
      case "check-again":
      case "resume":
        return void controller.checkAgain();
      case "copy-command":
        return callbacks.copy(t?.dataset.command ?? "");
      case "copy-code": {
        const code = t?.parentElement?.querySelector("code")?.textContent;
        return code ? callbacks.copy(code) : undefined;
      }
      case "open-diff":
        return void controller.openDiff(id);
    }
  });
  return controller;
}

/** The file's bytes as base64, without the `data:` prefix. */
function toBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ""));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}
