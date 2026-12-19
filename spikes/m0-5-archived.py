#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
# Copyright (C) 2026 Farmhand contributors
"""M0-5: where does Claude desktop keep "archived" sessions, and can Farmhand read it?

Read-only. Looks at <Application Support>/Claude/claude-code-sessions/<account>/<org>/local_*.json
and prints only counts and key names: never titles, paths or ids.
"""
import glob
import json
import os
import pathlib
import sys

root = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else pathlib.Path.home() / "Library/Application Support/Claude/claude-code-sessions"
files = glob.glob(str(root / "*" / "*" / "local_*.json"))
print(f"{len(files)} session records under {root.name}/<account>/<org>/")
records = [json.load(open(f, encoding="utf-8")) for f in files]
archived = [r for r in records if r.get("isArchived")]
print(f"isArchived true: {len(archived)}; with archiveSetAtMs: {sum('archiveSetAtMs' in r for r in archived)}")
need = ("sessionId", "cliSessionId", "cwd", "createdAt", "lastActivityAt", "isArchived", "title")
print("every record has:", [k for k in need if all(k in r for r in records)])
home = pathlib.Path.home()
linked = sum(bool(list(home.glob(f".claude*/projects/*/{r['cliSessionId']}.jsonl"))) for r in records)
print(f"records whose cliSessionId has a JSONL in a ~/.claude* store: {linked} of {len(records)}")
print("deleted_* entries:", len(glob.glob(str(root / "*" / "*" / "deleted_*"))))
accounts = [p for p in os.listdir(root) if (root / p).is_dir()]
print("account folders:", len(accounts))
for sid in sys.argv[2:]:
    hit = any(sid in open(f, encoding="utf-8").read() for f in files)
    print(f"headless spike session {sid[:8]}… in desktop's records: {hit}")
