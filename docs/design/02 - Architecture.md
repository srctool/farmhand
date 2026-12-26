---
tags: [farmhand, architecture]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 02 - Architecture

## Shape

```mermaid
flowchart TB
    subgraph VIEWS["views (TypeScript, Camouflage Material)"]
        SL["sessions (side)"]
        CH["chat (main, one tab per open chat)"]
        SP["session-panel (right)"]
    end
    subgraph SIDE["farmhand-sidecar (Rust)"]
        PM["profiles"]
        IDX["session index (reads the profile's JSONL store)"]
        RUN["runner: one claude process per active chat"]
        CODEC["stream-json codec"]
        PERM["permission bridge"]
        OUT["outputs tracker"]
    end
    HOST["Croft host: process, fs.changed, settings, permission prompt, croft mcp, openers"]
    CC["claude (user's Claude Code)"]
    STORE[("profile folder: settings, MCP config, projects/<path>/<id>.jsonl")]
    VIEWS -- "plugin API" --> HOST -- "JSON-RPC" --> SIDE
    RUN -- "spawn through host, stdin/stdout stream-json" --> CC
    CC --> STORE
    IDX -- "read only, fs.changed" --> STORE
    CC -- "MCP: croft mcp (tools + permission tool)" --> HOST
    HOST -- "permission request" --> PERM
```

## Components

| Unit | Holds |
|---|---|
| `farmhand-core::claude` | finding `claude`, version check, building argv and environment per profile and chat |
| `farmhand-core::stream` | the `stream-json` codec: parses events (system init, assistant deltas, tool use, tool result, usage, result) into Farmhand's event model; writes user messages |
| `farmhand-core::store` | reads a profile's session store (JSONL per session) into an index: id, title, first and last time, cwd, message count; never writes it |
| `farmhand-core::profiles` | profiles (name, icon, folder), default per field, sign-in status from Claude Code's own status output |
| `farmhand-core::outputs` | tracks files written by tool uses (Edit, Write, Bash with known writes) and asks Graft's `scm` for line counts |
| `farmhand-sidecar` | RPC, chat lifecycle, the permission bridge, events to views |
| `views/sessions` | profile menu, New, search, list grouped by day |
| `views/chat` | message list (virtualized), tool rows, checklists, permission cards, prompt box |
| `views/session-panel` | Environment, Context, Connectors, Outputs |

## Running Claude Code

| Concern | Design (flags to confirm in spike M0-2) |
|---|---|
| Start | `claude -p --input-format stream-json --output-format stream-json --verbose` in the project root |
| Resume | `--resume <session-id>` |
| Profile | environment `CLAUDE_CONFIG_DIR=<profile folder>` (unset for the default `~/.claude`) |
| Croft's tools | `--mcp-config` with a `croft` server running `croft mcp` (added to the profile's own servers, not replacing them) |
| Permissions | `--permission-prompt-tool mcp__croft__farmhand_permission`: Claude Code asks this tool; the host routes it to Farmhand's sidecar, which shows Croft's prompt and answers allow or deny |
| Run in Tend | `--append-system-prompt` with a short instruction to use `tend_*` tools for builds, runs, servers, tests and logs (Croft ADR-59) |
| Model, effort | the prompt box's menus map to Claude Code's flags or slash commands |
| Stop | sends an interrupt on stdin if supported; otherwise ends the process; the session stays resumable |

One process per **active** chat. An idle chat has no process; sending a message resumes it. Processes are started through the host's `process` permission, with a cleaned environment plus the profile's folder.

## Session store

Claude Code keeps each session as a JSONL file under `<profile folder>/projects/<encoded project path>/<session-id>.jsonl` (encoding to confirm in M0-2). Farmhand:
- **reads** them to list and show sessions, and watches the folder through the host's `fs.changed`;
- **never writes** them; renames and pins live in Farmhand's settings, keyed by session id;
- keeps a small cache index (SQLite in the sprout's cache folder) so 1,000 sessions list fast (NFR-2).

## Profiles

| Field | |
|---|---|
| `id`, `name`, `icon` | Farmhand's own |
| `folder` | the Claude Code config folder (`~/.claude`, `~/.claude-work`) |
| default per field | in field settings (`farmhand.defaultProfile`) |
| sign-in status | read by running Claude Code's status command with that folder, cached for 10 minutes |

Profiles are stored in Farmhand's settings (field-independent), exported with a field without sign-ins or chats.

## Permissions (Croft)

| Permission | For |
|---|---|
| `process` `claude` | running Claude Code |
| `fs` read: profile folders | listing sessions; status |
| `fs` read: project | `@` file picker, attachments |
| `env` `CLAUDE_CONFIG_DIR` | per profile |
| `mcp` contribute `farmhand_permission` (internal) | the permission bridge |

## Window scope, modes and isolation (Croft ADR-62)

| Concern | Design |
|---|---|
| Scope | `[scope] state = "window"`: one Farmhand per window, not stopped on `field.switched`; its sidecar keeps running chats |
| Modes | the same views in two areas: workbench (main) and companion (right rail); a mode switch moves the `chat` view and keeps the store |
| Pinning | `chat = { profileId, root }`; set when started, never changed by window switches |
| MCP tools per chat | the `croft mcp` instance for a chat is started with the chat's field (the project's field), so it lists only that field's enabled sprouts' tools |
| Folder isolation | `cwd = root`; `--add-dir` only for folders the user adds in the session panel; Farmhand refuses to add a folder that belongs to a project open under another profile's chat |
| Handoff | `farmhand.handoff`: copies chosen files into a staging area, opens or starts the target chat, and asks the user to confirm the destination path before copying; the note is sent as a user message in the target chat |

## State and freezing

- Open chats, scroll positions and drafts are saved with `saveState`; a running chat keeps Farmhand live (`keepAlive` while any chat runs).
- Frozen Farmhand with no running chats restores its list and open chat tabs from the store.

## Errors

| Code | When |
|---|---|
| `farmhand-claude-find-notFound` | `claude` isn't installed or not on `PATH` |
| `farmhand-claude-version-tooOld` | below the minimum version |
| `farmhand-claude-auth-signedOut` | the profile isn't signed in |
| `farmhand-chat-run-exited` | the process ended unexpectedly; shows the last stderr lines with **Show output** |
| `farmhand-store-read-unknownFormat` | a session line Farmhand can't parse; shown as "unsupported event", never fatal |
