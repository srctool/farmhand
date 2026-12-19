#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Copyright (C) 2026 Farmhand contributors
#
# M0-4: does a chat in an existing Claude Code config folder reuse its sign-in?
# Prints sign-in status for the same folder spelled four ways, then runs one tiny Haiku chat for
# each folder given. Never prints account details. Usage: spikes/m0-4-signin.sh [folder ...]
set -u
status() { python3 -c 'import json,sys;d=json.load(sys.stdin);print("loggedIn=%s expires=%s"%(d.get("loggedIn"),d.get("loginExpiresAt")))'; }
chat() { printf '{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Reply with exactly: pong"}]}}\n' |
  timeout 90 claude -p --input-format stream-json --output-format stream-json --verbose --model haiku 2>&1 |
  python3 -c 'import sys,json
for l in sys.stdin:
    try: d=json.loads(l)
    except Exception: continue
    if d.get("type")=="result": print("is_error=%s result=%s"%(d.get("is_error"),str(d.get("result"))[:70]))'; }
cd "$(mktemp -d)" || exit 1
echo "default, CLAUDE_CONFIG_DIR unset:   $(env -u CLAUDE_CONFIG_DIR claude auth status | status)"
echo "default, set to ~/.claude:           $(CLAUDE_CONFIG_DIR="$HOME/.claude" claude auth status | status)"
for f in "$@"; do
  echo "$f exact:                $(CLAUDE_CONFIG_DIR="$f" claude auth status | status)"
  echo "$f trailing slash:       $(CLAUDE_CONFIG_DIR="$f/" claude auth status | status)"
  echo "$f chat:                 $(env CLAUDE_CONFIG_DIR="$f" bash -c "$(declare -f chat); chat")"
done
echo "default chat, unset:                 $(env -u CLAUDE_CONFIG_DIR bash -c "$(declare -f chat); chat")"
echo "default chat, set to ~/.claude:      $(env CLAUDE_CONFIG_DIR="$HOME/.claude" bash -c "$(declare -f chat); chat")"
