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
    if (focused && next) {
      next.focus();
      if (caret !== null) next.setSelectionRange(caret, caret);
    }
  };
  controller.subscribe(paint);
  el.addEventListener("input", (e) => {
    if (e.target instanceof HTMLTextAreaElement) controller.setDraft(e.target.value);
  });
  el.addEventListener("keydown", (e) => {
    if (e.target instanceof HTMLTextAreaElement) {
      if (keyAction(e.key, e.shiftKey, e.isComposing) === "send") {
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
      case "open-tend":
        return callbacks.openTend(id);
    }
  });
  return controller;
}
