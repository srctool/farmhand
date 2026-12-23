// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The sessions page: connects to Croft, then mounts the session list. */

import { connectView } from "@srctool/farmhand-sdk";
import { applyTheme, hostFrom, projectRoot, subscribe } from "@srctool/farmhand-shared";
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

  const root = await projectRoot(croft).catch(() => null);
  if (root === null) {
    app.textContent = "Open a project to see its chats.";
  } else {
    const controller = mount(app, hostFrom(croft), root, {
      // The chat view listens for this command and opens the session (the only link between the two pages).
      open: (sessionId, profileId) =>
        void croft
          .request("commands.execute", {
            id: sessionId === null ? "farmhand.newChat" : "farmhand.resumeChat",
            args: { sessionId, profileId: profileId ?? null },
          })
          .catch(() => null),
    });
    await controller.load();
    await subscribe(croft, ["chat.state", "profile.status", "profile.changed"], (name, payload) => {
      if (name === "chat.state") void controller.onChatState();
      else if (name === "profile.status")
        controller.onProfileStatus(payload as Parameters<typeof controller.onProfileStatus>[0]);
      else {
        const current = (payload as { current?: string } | null)?.current;
        if (current) void controller.switchProfile(current);
      }
    });
  }
}

if (el) {
  main(el).catch((e: unknown) => {
    el.textContent = e instanceof Error ? e.message : String(e);
  });
}
