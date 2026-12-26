// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/**
 * Farmhand's commands (Croft ADR-50, ADR-51). The host owns the menu and the keys; it runs a command
 * through `commands.execute` and the sidecar hands it to the views as the event `srctool.farmhand.command`.
 * This list is the same as `[[contributes.commands]]` in `sprout.toml`; a test keeps them equal.
 */

export const COMMANDS = [
  { id: "farmhand.newChat", title: "New Chat", keybinding: "mod+n", part: "chat" },
  { id: "farmhand.resumeChat", title: "Resume a Chat…", keybinding: null, part: "chat" },
  { id: "farmhand.stop", title: "Stop", keybinding: "mod+.", part: "chat" },
  { id: "farmhand.focusPrompt", title: "Focus the Prompt", keybinding: "mod+l", part: "chat" },
  { id: "farmhand.findInChat", title: "Find in Chat", keybinding: "mod+f", part: "chat" },
  {
    id: "farmhand.switchMode",
    title: "Switch Between Workbench and Companion",
    keybinding: "mod+alt+i",
    part: "chat",
  },
  { id: "farmhand.manageProfiles", title: "Profiles…", keybinding: null, part: "chat" },
] as const;

export type CommandId = (typeof COMMANDS)[number]["id"];

/** The event the sidecar publishes when the host ran a command: `{ id, args }`. */
export const COMMAND_TOPIC = "srctool.farmhand.command";

/** The event for a profile picked in the host's switcher: `{ current }`. */
export const PROFILE_CHANGED_TOPIC = "srctool.farmhand.profile.changed";

export function isCommandId(id: unknown): id is CommandId {
  return COMMANDS.some((c) => c.id === id);
}
