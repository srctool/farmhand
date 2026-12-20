// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Puts the chat on a page: repaints on state changes and turns keys and clicks into controller calls. */

import { ChatController, type Options } from "./controller.js";
import { keyAction } from "./prompt.js";
import { render } from "./render.js";

export interface Callbacks {
  copy(text: string): void;
  openTend(toolUseId: string): void;
}

export function mount(el: HTMLElement, options: Options, callbacks: Callbacks): ChatController {
  const controller = new ChatController(options);
  const paint = () => {
    const box = el.querySelector("textarea");
    const focused = box === document.activeElement;
    const caret = box?.selectionStart ?? null;
    el.innerHTML = render(controller.state);
    const next = el.querySelector("textarea");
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
  };
  // The find box keeps focus across repaints while you type in it.
  let findHadFocus = false;
  const beforePaint = controller.subscribe(() => {
    findHadFocus = document.activeElement?.matches("input[data-find]") ?? false;
  });
  void beforePaint;
  controller.subscribe(paint);
  el.addEventListener("input", (e) => {
    if (e.target instanceof HTMLTextAreaElement) controller.setDraft(e.target.value);
    else if (e.target instanceof HTMLInputElement && e.target.matches("[data-find]"))
      controller.setFind(e.target.value);
  });
  el.addEventListener("keydown", (e) => {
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
      case "toggle-tool":
        return controller.toggleTool(id);
      case "show-all":
        return controller.showAll(id);
      case "check-again":
      case "resume":
        return void controller.checkAgain();
      case "copy-command":
        return callbacks.copy(t?.dataset.command ?? "");
      case "copy-code": {
        const code = t?.parentElement?.querySelector("code")?.textContent;
        return code ? callbacks.copy(code) : undefined;
      }
      case "open-tend":
        return callbacks.openTend(id);
    }
  });
  return controller;
}
