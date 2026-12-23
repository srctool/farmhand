// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/**
 * What the panel asks of Graft (FR-18), always through Croft: `providers.call` on the `scm` interface
 * for line counts, and `openers.open` for the diff. Farmhand never calls Graft itself (Croft ADR-49).
 */

import { type Peer, pathOfUri } from "@srctool/farmhand-shared";

export interface Lines {
  adds: number;
  dels: number;
}

export interface Graft {
  available(): Promise<boolean>;
  /** The open project, with its folder as a path; `null` when none is open. */
  project(): Promise<{ id: string; root: string } | null>;
  /** The file's uncommitted line counts; `null` when Graft cannot say. */
  lines(projectId: string, file: string): Promise<Lines | null>;
  /** Asks Croft to open the file's diff; `false` when nothing opened it. */
  openDiff(projectId: string, file: string): Promise<boolean>;
}

interface Diff {
  binary: boolean;
  tooLarge: boolean;
  hunks: { lines: { kind: "context" | "added" | "removed" }[] }[];
}

export function graftFrom(peer: Peer): Graft {
  return {
    async available() {
      const r = (await peer.request("providers.available", { interface: "scm" })) as {
        available: boolean;
      };
      return r.available;
    },
    async project() {
      const { project } = (await peer.request("projects.active")) as {
        project: { id: string } | null;
      };
      if (!project) return null;
      const { roots } = (await peer.request("projects.roots", { projectId: project.id })) as {
        roots: string[];
      };
      const first = roots[0];
      return first === undefined ? null : { id: project.id, root: pathOfUri(first) };
    },
    async lines(projectId, file) {
      const d = (await peer.request("providers.call", {
        interface: "scm",
        method: "diff",
        params: { root: `croft://local/${projectId}/`, path: file, side: "worktree" },
      })) as Diff;
      // No hunks also means "not tracked by Git": no number is better than "+0 −0".
      if (d.binary || d.tooLarge || d.hunks.length === 0) return null;
      const all = d.hunks.flatMap((h) => h.lines);
      return {
        adds: all.filter((l) => l.kind === "added").length,
        dels: all.filter((l) => l.kind === "removed").length,
      };
    },
    async openDiff(projectId, file) {
      // Croft reads the path as it is written, so it is not percent-encoded.
      const r = (await peer.request("openers.open", {
        uri: `croft://local/${projectId}/${file}`,
        preferSprout: "srctool.graft",
      })) as { opened: boolean };
      return r.opened;
    },
  };
}
