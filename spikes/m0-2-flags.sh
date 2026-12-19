#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Copyright (C) 2026 Farmhand contributors
#
# M0-2: exercises every Claude Code flag Farmhand's design relies on, against the real `claude`.
# Uses a scratch project folder, `--model haiku` and tiny prompts; creates sessions in the default
# profile (~/.claude) under the scratch folder's project key. Prints one line per question.
# Usage: spikes/m0-2-flags.sh [scratch-dir]
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
S="${1:-$(mktemp -d)}"; mkdir -p "$S/proj"; cd "$S/proj" || exit 1
user() { printf '{"type":"user","message":{"role":"user","content":[{"type":"text","text":"%s"}]}}\n' "$1"; }
CC=(claude -p --input-format stream-json --output-format stream-json --verbose --model haiku)
field() { python3 -c 'import json,sys
for l in sys.stdin:
    d=json.loads(l)
    if '"$1"': print('"$2"'); break'; }

echo "version: $(claude --version)"
user "Reply with exactly: pong" | "${CC[@]}" --include-partial-messages --replay-user-messages > "$S/a.jsonl"
SID=$(field 'd.get("type")=="result"' 'd["session_id"]' < "$S/a.jsonl")
echo "stream-json in/out, partial deltas: $(grep -c content_block_delta "$S/a.jsonl") delta events; session $SID"
echo "store path: $(ls ~/.claude/projects/*/"$SID".jsonl)"
user "Which word did I ask for? One word." | "${CC[@]}" --resume "$SID" > "$S/b.jsonl"
SID2=$(field 'd.get("type")=="result"' 'd["session_id"]' < "$S/b.jsonl")
echo "resume keeps the session id: $([ "$SID" = "$SID2" ] && echo yes || echo "no ($SID2)")"

cat > "$S/cfg.json" <<JSON
{"mcpServers":{"croft":{"command":"python3","args":["$HERE/perm_server.py"],"env":{"PERM_LOG":"$S/perm.log"}}}}
JSON
for mode in 0 1; do
  : > "$S/perm.log"
  user "Use the Bash tool to run: touch farmhand-spike.txt  Then say done." | PERM_DENY=$mode "${CC[@]}" \
    --mcp-config "$S/cfg.json" --permission-prompt-tool mcp__croft__farmhand_permission \
    --permission-mode manual --setting-sources project > "$S/p$mode.jsonl"
  echo "permission tool (deny=$mode): tools/call seen $(grep -c '"tools/call"' "$S/perm.log") time(s); file created: $([ -e farmhand-spike.txt ] && echo yes || echo no)"
  rm -f farmhand-spike.txt
done
user "Say hi." | "${CC[@]}" --append-system-prompt "End every reply with FARMHAND-OK." | grep -c FARMHAND-OK | sed 's/^/append-system-prompt applied (matches): /'

echo "interrupt: sending a control_request after 12 s into a 30 s sleep"
(user "Use Bash to run: sleep 30. Then say done."; sleep 12
 echo '{"type":"control_request","request_id":"req-int-1","request":{"subtype":"interrupt"}}'; sleep 6) \
  | "${CC[@]}" --permission-mode bypassPermissions > "$S/int.jsonl"
grep -c '"control_response"' "$S/int.jsonl" | sed 's/^/interrupt acknowledged (control_response lines): /'

mkdir -p "$S/emptyprof"
echo "sign-in status, default profile: $(claude auth status | python3 -c 'import json,sys;print(json.load(sys.stdin)["loggedIn"])')"
echo "sign-in status, empty folder:    $(CLAUDE_CONFIG_DIR="$S/emptyprof" claude auth status | python3 -c 'import json,sys;print(json.load(sys.stdin)["loggedIn"])')"
