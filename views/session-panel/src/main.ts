// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The session panel page: connects to Croft, then shows the panel for the running chat. */

import { connectView } from "@srctool/farmhand-sdk";
import { applyTheme, graftFrom, hostFrom, subscribe } from "@srctool/farmhand-shared";
import { mount } from "./mount.js";

// The host sends `initialize` when the frame has loaded, and a module that is still waiting at its top
// level holds the load event back: so the page connects at once and does its waiting in `main`.
const croft = connectView();
const el = document.getElementById("app");

async function main(app: HTMLElement): Promise<void> {
  const init = await croft.ready;
  applyTheme(document.documentElement.style, init.theme as Record<string, string> | undefined);
  croft.onNotification("events.event", (p) => {
    const e = p as { topic?: string; payload?: { tokens?: Record<string, string> } };
    if (e.topic === "theme.changed") applyTheme(document.documentElement.style, e.payload?.tokens);
  });

  const host = hostFrom(croft);
  const callbacks = {
    // Croft has no folder dialog in the plugin API (v0.6): the path is typed.
    pickFolder: async () => {
      const { value } = (await croft.request("ui.input", {
        prompt: "Folder to add to this chat",
        placeholder: "/path/to/folder",
      })) as { value: string | null };
      return value?.trim() ? value.trim() : null;
    },
    showLog: () => undefined,
  };
  const controller = mount(app, host, callbacks, graftFrom(croft));

  /** The panel follows the first chat that runs; with none it shows nothing. */
  async function follow(): Promise<void> {
    const { chats } = await host.call<{ chats: { chatId: string }[] }>("farmhand.chat.running", {});
    await controller.show(chats[0]?.chatId ?? null);
  }
  await controller.loadTend();
  await follow().catch(() => null);
  await subscribe(croft, ["chat.state"], () => void follow().catch(() => null));
}

if (el) {
  main(el).catch((e: unknown) => {
    el.textContent = e instanceof Error ? e.message : String(e);
  });
}
