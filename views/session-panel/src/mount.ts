// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Puts the session panel on a page: repaints on state changes and turns clicks into controller calls. */

import type { Host } from "@srctool/farmhand-protocol";
import type { Graft } from "@srctool/farmhand-shared";
import { PanelController } from "./controller.js";
import { render } from "./render.js";

export interface Callbacks {
  /** Asks the host for a folder; `null` when the user cancels. */
  pickFolder(): Promise<string | null>;
  /** Shows a failed connector's log (the chat's output). */
  showLog(connector: string): void;
}

export function mount(
  el: HTMLElement,
  host: Host,
  callbacks: Callbacks,
  graft: Graft | null = null,
): PanelController {
  const controller = new PanelController(host, graft);
  controller.subscribe((s) => {
    el.innerHTML = render(s);
  });
  el.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-action]") : null;
    switch (t?.dataset.action) {
      case "refresh":
        return void controller.refresh();
      case "compact":
        return void controller.compact();
      case "add-folder":
        return void callbacks.pickFolder().then((f) => (f ? controller.addFolder(f) : undefined));
      case "open-diff":
        return void controller.openDiff(t?.dataset.path ?? "");
      case "open-file":
        return void controller.openFile(t?.dataset.path ?? "");
      case "tend-run":
        return void controller.setTend({ runInTend: (t as HTMLInputElement).checked });
      case "tend-mirror":
        return void controller.setTend({ mirror: (t as HTMLInputElement).checked });
      case "review-all":
        return void controller.reviewAll();
      case "show-log":
        return callbacks.showLog(t?.dataset.name ?? "");
    }
  });
  el.innerHTML = render(controller.state);
  return controller;
}
