# SPDX-License-Identifier: MPL-2.0
# Copyright (C) 2026 Farmhand contributors
"""M0-2 stub: a stdio MCP server standing in for `croft mcp` with one tool, farmhand_permission.
PERM_DENY=1 makes it deny; PERM_LOG=<file> records every request it receives."""
import json, sys, os
LOG = os.environ.get("PERM_LOG", "/dev/null")
def send(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    if not line.strip(): continue
    m = json.loads(line)
    with open(LOG, "a") as f: f.write(line)
    i, meth = m.get("id"), m.get("method")
    if meth == "initialize":
        send({"jsonrpc":"2.0","id":i,"result":{"protocolVersion":m["params"].get("protocolVersion","2025-06-18"),"capabilities":{"tools":{}},"serverInfo":{"name":"croftstub","version":"0"}}})
    elif meth == "tools/list":
        send({"jsonrpc":"2.0","id":i,"result":{"tools":[{"name":"farmhand_permission","description":"permission prompt","inputSchema":{"type":"object","properties":{"tool_name":{"type":"string"},"input":{"type":"object"}},"required":["tool_name","input"]}}]}})
    elif meth == "tools/call":
        a = m["params"]["arguments"]
        deny = os.environ.get("PERM_DENY") == "1"
        res = {"behavior":"deny","message":"denied by stub"} if deny else {"behavior":"allow","updatedInput":a.get("input",{})}
        send({"jsonrpc":"2.0","id":i,"result":{"content":[{"type":"text","text":json.dumps(res)}]}})
    elif i is not None:
        send({"jsonrpc":"2.0","id":i,"result":{}})
