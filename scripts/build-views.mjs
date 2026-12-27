// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

// Bundles each view's page into `dist/views/<view>/` (index.html and main.js): a view can only load
// its own files, so the controllers, the protocol types and Croft's view client go into one file.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
// [page, the package it is built from, its HTML]: the companion is the chat view in a second page.
const pages = [
  ["chat", "chat", "index.html"],
  ["companion", "chat", "companion.html"],
  ["sessions", "sessions", "index.html"],
  ["session-panel", "session-panel", "index.html"],
];
// One sheet for every page, inlined: a view then loads nothing but its own two files.
const style = readFileSync(join(root, "views", "shared", "style.css"), "utf8");
const mark = "/* farmhand:style */";
for (const [view, pkg, html] of pages) {
  const out = join(root, "dist", "views", view);
  mkdirSync(out, { recursive: true });
  await build({
    entryPoints: [join(root, "views", pkg, "src", "main.ts")],
    outfile: join(out, "main.js"),
    bundle: true,
    format: "esm",
    target: "es2022",
    // Top-level await in the pages needs a module script, which the pages are.
    minify: false,
    sourcemap: false,
    logLevel: "warning",
  });
  const page = readFileSync(join(root, "views", pkg, html), "utf8");
  if (!page.includes(mark)) throw new Error(`views/${pkg}/${html} has no ${mark}`);
  writeFileSync(
    join(out, "index.html"),
    page.replace(mark, () => style),
  );
}
