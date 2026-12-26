// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** F5 as an HTML string: a pure function of the state, so every state is testable. */

import type { Connector } from "@srctool/farmhand-protocol";
import type { OutputFile, PanelState, Section } from "./controller.js";

export function escapeHtml(s: string): string {
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export function render(s: PanelState): string {
  if (!s.chatId) return `<div class="empty"><p>Open a chat to see its session.</p></div>${tend(s)}`;
  return `${environment(s)}${outputs(s)}${context(s)}${connectors(s)}${tend(s)}`;
}

function placeholder<T>(sec: Section<T>, ready: (v: T) => string): string {
  if (sec.status === "loading") return `<div class="skeleton" aria-busy="true"></div>`;
  if (sec.status === "error")
    return `<p class="error" role="alert">${escapeHtml(sec.message)}</p><button data-action="refresh">Retry</button>`;
  return ready(sec.value);
}

function environment(s: PanelState): string {
  return `<section class="environment"><h3>Environment</h3>${placeholder(
    s.folders,
    (f) =>
      `<dl><dt>Where</dt><dd>This computer</dd><dt>Working folder</dt><dd class="path">${escapeHtml(
        f.root,
      )}</dd>${
        f.added.length
          ? `<dt>Added folders</dt>${f.added.map((p) => `<dd class="path">${escapeHtml(p)}</dd>`).join("")}`
          : ""
      }</dl><button data-action="add-folder">Add a folder…</button>${
        s.folderError ? `<p class="error" role="alert">${escapeHtml(s.folderError)}</p>` : ""
      }`,
  )}</section>`;
}

function tend(s: PanelState): string {
  if (!s.tend) return "";
  const box = (action: string, on: boolean, label: string) =>
    `<label><input type="checkbox" data-action="${action}"${on ? " checked" : ""}> ${label}</label>`;
  return `<section class="tend"><h3>Tend</h3>${box(
    "tend-run",
    s.tend.runInTend,
    "Run builds and tests in Tend",
  )}${box("tend-mirror", s.tend.mirror, "Send other shell commands and their output to Tend")}</section>`;
}

function counts(f: OutputFile): string {
  if (f.adds !== null && f.dels !== null)
    return `<span class="adds">+${f.adds}</span><span class="dels">−${f.dels}</span>`;
  return f.created ? `<span class="chip">New</span>` : "";
}

function outputs(s: PanelState): string {
  return `<section class="outputs"><h3>Outputs</h3>${placeholder(s.outputs, (files) => {
    if (files.length === 0) return `<p class="muted">No files changed yet.</p>`;
    const rows = files
      .map((f) => {
        const name = escapeHtml(f.inProject ?? f.path);
        const label =
          f.inProject && s.graft
            ? `<button data-action="open-diff" data-path="${name}">${name}</button>`
            : `<span class="path">${name}</span>`;
        const open = f.inProject
          ? `<button data-action="open-file" data-path="${name}">Open in Tend</button>`
          : "";
        return `<li>${label}${counts(f)}${open}</li>`;
      })
      .join("");
    return `<ul>${rows}</ul>${
      s.graft && files.some((f) => f.inProject)
        ? `<button data-action="review-all">Review in Graft</button>`
        : ""
    }${s.openError ? `<p class="error" role="alert">${escapeHtml(s.openError)}</p>` : ""}`;
  })}</section>`;
}

/** The bar's width is clamped: a window can be passed by a turn that is not yet compacted. */
export function barPercent(percent: number): number {
  return Math.max(0, Math.min(100, Math.round(percent)));
}

function context(s: PanelState): string {
  return `<section class="context"><h3>Context</h3>${placeholder(s.context, (c) => {
    if (c.percent === null || c.windowTokens === null) return `<p class="muted">No turn yet.</p>`;
    const pct = barPercent(c.percent);
    return `<div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><span style="width:${pct}%"></span></div><p>${pct}% used · ${(c.usedTokens ?? 0).toLocaleString("en-US")} of ${c.windowTokens.toLocaleString("en-US")} tokens</p><button data-action="compact"${
      s.compacting ? " disabled" : ""
    }>${s.compacting ? "Compacting…" : "Compact"}</button>`;
  })}</section>`;
}

function connector(c: Connector): string {
  const failed = c.status === "failed";
  const mark = c.needsSignIn
    ? `<span class="chip warn">Needs sign-in</span>`
    : failed
      ? `<span class="chip fail">Failed</span>`
      : `<span class="chip">${escapeHtml(String(c.status))}</span>`;
  return `<li class="${failed ? "failed" : ""}"><span class="name">${escapeHtml(c.name)}</span>${mark}${
    c.tools ? `<span class="tools">${c.tools} tools</span>` : ""
  }${
    failed
      ? `<button data-action="show-log" data-name="${escapeHtml(c.name)}">Show log</button>`
      : ""
  }</li>`;
}

function connectors(s: PanelState): string {
  return `<section class="connectors"><h3>Connectors</h3>${placeholder(s.connectors, (list) =>
    list.length === 0
      ? `<p class="muted">No connectors.</p>`
      : `<ul>${list.map(connector).join("")}</ul>`,
  )}</section>`;
}
