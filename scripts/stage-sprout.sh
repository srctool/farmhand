#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Copyright (C) 2026 Farmhand contributors
#
# Puts the sprout together the way Croft loads it: manifest, icon, the sidecar binary and the built
# view pages. `scripts/stage-sprout.sh [folder]` (default `dist/sprout`); then
# `croft`'s real-app check runs on it: CROFT_SMOKE=1 CROFT_SMOKE_SPROUT=<folder> croft.
set -eu
cd "$(dirname "$0")/.."
out="${1:-dist/sprout}"
cargo build --release -p farmhand-sidecar
node scripts/build-views.mjs
rm -rf "$out"
mkdir -p "$out/bin" "$out/dist"
cp sprout.toml icon.svg "$out/"
cp "${CARGO_TARGET_DIR:-target}/release/farmhand-sidecar" "$out/bin/"
cp -R dist/views "$out/dist/views"
echo "staged: $out"
