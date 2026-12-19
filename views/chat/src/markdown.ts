// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** A small, safe Markdown subset: code blocks, inline code, bold, italics, line breaks. Everything is escaped first. */

export function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function inline(escaped: string): string {
  return escaped
    .replace(/`([^`\n]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, "$1<em>$2</em>");
}

/** Renders Markdown to HTML. Links and images are left as text: a message never loads anything (ADR-18). */
export function renderMarkdown(source: string, caret = false): string {
  const out: string[] = [];
  const parts = source.split(/^```/m);
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf("\n");
      const lang = nl >= 0 ? part.slice(0, nl).trim() : "";
      const code = nl >= 0 ? part.slice(nl + 1) : part;
      out.push(
        `<pre data-lang="${escapeHtml(lang)}"><button data-action="copy-code">Copy</button><code>${escapeHtml(code.replace(/\n$/, ""))}</code></pre>`,
      );
    } else if (part.trim()) {
      out.push(`<p>${inline(escapeHtml(part.trim())).replaceAll("\n", "<br>")}</p>`);
    }
  });
  const html = out.join("");
  return caret ? `${html}<span class="caret" aria-hidden="true"></span>` : html;
}
