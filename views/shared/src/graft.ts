// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/**
 * What the views ask of Graft (FR-18), always through Croft: `providers.call` on the `scm` interface
 * for line counts, and `openers.open` for the diff. Farmhand never calls Graft itself (Croft ADR-49).
 */

import { type Peer, pathOfUri } from "./croft.js";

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
  /** Asks Croft to open the file itself in Tend; `false` when nothing opened it. */
  openFile(projectId: string, file: string): Promise<boolean>;
  /** Asks Croft to open all these files for review; `false` when nothing opened them. */
  openReview(projectId: string, files: readonly string[]): Promise<boolean>;
}

/** The path inside `root`, or `null` when the file is outside it. */
export function insideRoot(root: string, path: string): string | null {
  const clean = path.replaceAll("\\", "/");
  const base = `${root.replaceAll("\\", "/").replace(/\/+$/, "")}/`;
  return clean.startsWith(base) ? clean.slice(base.length) : null;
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
    async openFile(projectId, file) {
      const r = (await peer.request("openers.open", {
        uri: `croft://local/${projectId}/${file}`,
        preferSprout: "srctool.tend",
      })) as { opened: boolean };
      return r.opened;
    },
    async openReview(projectId, files) {
      // Graft's own form (its S1-17): one address, the files in the query. Croft needs
      // srctool/croft#253 to hand it over; an older one answers that there is no such file.
      const query = new URLSearchParams(files.map((f) => ["review", f]));
      const r = (await peer.request("openers.open", {
        uri: `croft://local/${projectId}/?${query}`,
        preferSprout: "srctool.graft",
      })) as { opened: boolean };
      return r.opened;
    },
  };
}
