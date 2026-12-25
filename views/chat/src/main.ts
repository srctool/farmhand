// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The chat page: connects to Croft, then mounts the chat. Everything it does goes through the plugin API. */

import {
  type ChatEvent,
  type ChatStateEvent,
  isCommandId,
  type ProfileStatusEvent,
  type ProfilesList,
} from "@srctool/farmhand-protocol";
import { connectView } from "@srctool/farmhand-sdk";
import { applyTheme, graftFrom, hostFrom, projectRoot, subscribe } from "@srctool/farmhand-shared";
import { type PickItem, signInCommandFor } from "./controller.js";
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
  const root = await projectRoot(croft).catch(() => null);
  if (root === null) {
    app.textContent = "Open a project to chat in it.";
  } else {
    const { profiles, current } = await host.call<ProfilesList>("farmhand.profiles.list", {});
    const profile = profiles.find((p) => p.id === current) ?? profiles[0];
    const controller = mount(
      app,
      {
        host,
        root,
        graft: graftFrom(croft),
        profileId: profile?.id ?? current,
        profileName: profile?.name ?? "Default",
        signInCommand: signInCommandFor(profile?.folder),
      },
      {
        copy: (text) => void navigator.clipboard.writeText(text),
      },
    );
    const quickPick = async (items: PickItem[]) => {
      const { ids } = (await croft.request("ui.quickPick", {
        items,
        placeholder: "Resume a chat",
      })) as { ids: string[] | null };
      return ids?.[0] ?? null;
    };
    await subscribe(
      croft,
      ["chat.event", "chat.state", "profile.status", "command"],
      (name, payload) => {
        if (name === "chat.event") {
          const p = payload as { chatId: string; event: ChatEvent };
          if (p.chatId === controller.chatId) controller.onEvent(p.event);
        } else if (name === "chat.state") controller.onState(payload as ChatStateEvent);
        else if (name === "profile.status")
          void controller.onProfileStatus(payload as ProfileStatusEvent);
        else {
          const id = (payload as { id?: unknown } | null)?.id;
          const args = (
            payload as { args?: { sessionId?: string | null; profileId?: string | null } } | null
          )?.args;
          if (id === "farmhand.resumeChat") {
            if (args?.sessionId)
              void controller.open({
                sessionId: args.sessionId,
                profileId: args.profileId ?? null,
              });
            else void controller.pickChat(quickPick).catch(() => undefined);
          } else if (isCommandId(id)) controller.command(id);
        }
      },
    );
    await controller.takeDraft();
    // What Croft keeps when the view is frozen: the chat to open again.
    croft.handle("lifecycle.saveState", () => ({ state: { chatId: controller.chatId } }));
  }
}

if (el) {
  main(el).catch((e: unknown) => {
    el.textContent = e instanceof Error ? e.message : String(e);
  });
}
