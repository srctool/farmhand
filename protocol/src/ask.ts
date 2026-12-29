// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/**
 * Code another sprout asked Farmhand about (`srctool.farmhand/ask@1`, method `attach`). The sidecar
 * takes the call and keeps the reference until a chat view takes it with `farmhand.ask.take`.
 */
export interface Ask {
  /** The project root, a `croft://` address. */
  root: string;
  /** Under `root`, with `/` separators. */
  path: string;
  /** From 1, both ends included. */
  startLine: number;
  endLine: number;
  /** At most 8 KB; empty on an empty line. */
  text: string;
  /** The text differs from the file on disk. */
  unsaved: boolean;
  languageId?: string;
  /** Dotted, such as `Greeting.text`. */
  symbol?: string;
}

/** `{}` answers `{asks: Ask[]}`, and forgets them. */
export const ASK_TAKE_METHOD = "farmhand.ask.take";
