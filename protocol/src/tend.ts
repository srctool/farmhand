// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** What Farmhand does about Tend (FR-23). */

/** `farmhand.tend.settings` and `farmhand.tend.set` result. */
export interface TendSettings {
  /** Tell Claude Code to use Tend's tools for builds, runs and logs. On by default. */
  runInTend: boolean;
  /** Publish finished shell commands for Tend to show. Off by default. */
  mirror: boolean;
}

/** `farmhand.tend.set` params: only what is given changes. */
export type SetTendParams = Partial<TendSettings>;

export const TendMethods = {
  settings: "farmhand.tend.settings",
  set: "farmhand.tend.set",
} as const;

/** The payload of `srctool.farmhand.agent.command` (Croft #251), sent only while mirroring is on. */
export interface AgentCommand {
  agent: string;
  chat: { id: string };
  command: string;
  cwd: string;
  output: string;
}
