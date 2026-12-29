// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** The chat page: connects to Croft, then mounts the chat. Everything it does goes through the plugin API. */

import {
  type ChatEvent,
  type ChatStateEvent,
  isCommandId,
  MODE_METHOD,
  type ProfileStatusEvent,
  type ProfilesList,
  type Surface,
} from "@srctool/farmhand-protocol";
import { connectView } from "@srctool/farmhand-sdk";
import {
  applyTheme,
  graftFrom,
  hostFrom,
  openProjects,
  projectName,
  projectRoot,
  subscribe,
} from "@srctool/farmhand-shared";
import { companionModes, type PickItem, signInCommandFor } from "./controller.js";
import { mount } from "./mount.js";

// The host sends `initialize` when the frame has loaded, and a module that is still waiting at its top
// level holds the load event back: so the page connects at once and does its waiting in `main`.
const croft = connectView();
const el = document.getElementById("app");
// The same page serves both surfaces; the companion's HTML says which it is (FR-26).
const surface: Surface =
  document.body.dataset["surface"] === "companion" ? "companion" : "workbench";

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
    const name = await projectName(croft).catch(() => null);
    const controller = mount(
      app,
      {
        host,
        root,
        ...(name ? { project: { root, name } } : {}),
        graft: graftFrom(croft),
        surface,
        projects: () => openProjects(croft),
        modes: companionModes(croft),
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
      ["chat.event", "chat.state", "profile.status", "command", "mode.changed", "ask"],
      (name, payload) => {
        if (name === "chat.event") {
          const p = payload as { chatId: string; event: ChatEvent };
          if (p.chatId === controller.chatId) controller.onEvent(p.event);
        } else if (name === "chat.state") {
          controller.onState(payload as ChatStateEvent);
          if (surface === "companion") void controller.loadChats();
        } else if (name === "ask") {
          // Another sprout is in front when it asks, so it is the companion that is on screen.
          if (surface === "companion") void controller.takeAsks();
        } else if (name === "mode.changed") {
          if ((payload as { mode?: string } | null)?.mode === surface) void controller.takeOver();
        } else if (name === "profile.status")
          void controller.onProfileStatus(payload as ProfileStatusEvent);
        else {
          const id = (payload as { id?: unknown } | null)?.id;
          const args = (
            payload as {
              args?: { sessionId?: string | null; profileId?: string | null; from?: string };
            } | null
          )?.args;
          if (id === "farmhand.switchMode") {
            if (args?.from === surface) void controller.switchMode();
          } else if (id === "farmhand.resumeChat") {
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
    // Croft says when a frozen or hidden view is in use again, and when a companion is put away.
    const report = (mode: Surface) => void host.call(MODE_METHOD, { mode }).catch(() => undefined);
    croft.onNotification("lifecycle.shown", () => {
      if (surface === "companion") report("companion");
      void controller.takeOver().then(() => controller.takeAsks());
    });
    croft.onNotification("lifecycle.hidden", () => {
      if (surface === "companion") report("workbench");
    });
    if (surface === "companion") {
      report("companion");
      await controller.loadChats();
    }
    await controller.takeDraft();
    // After the draft, so that a reference is added to it and not lost under it.
    await controller.takeAsks();
    // What Croft keeps when the view is frozen: the chat to open again.
    croft.handle("lifecycle.saveState", () => ({ state: { chatId: controller.chatId } }));
  }
}

if (el) {
  main(el).catch((e: unknown) => {
    el.textContent = e instanceof Error ? e.message : String(e);
  });
}
