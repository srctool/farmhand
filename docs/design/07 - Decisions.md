---
tags: [farmhand, decisions]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 07 - Decisions

Farmhand's own decisions. Decisions that affect Croft as a whole are in Croft's log (ADR-49 Farmhand, ADR-50 keys, ADR-51 menus, ADR-53 integrations, ADR-59 runs in Tend).

### FH-1 Drive the user's installed Claude Code, not an SDK (Accepted 2026-11-29)
- **Context:** Farmhand could embed the Claude Agent SDK or call the API, or run the `claude` CLI the user already has.
- **Decision:** run the user's `claude` in headless `stream-json` mode. Farmhand never handles credentials; sessions land in Claude Code's own store; Claude Code's settings, hooks, skills and MCP servers apply unchanged.
- **Consequences:** Farmhand depends on Claude Code's CLI flags and output format (nightly compatibility test); no Node runtime in the sidecar.

### FH-2 Permissions through Claude Code's permission-prompt tool, served by `croft mcp` (Proposed, confirm in M0-2)
- **Context:** Claude Code asks before running commands or editing files; in headless mode the question needs a channel.
- **Decision:** pass `--permission-prompt-tool` pointing at `farmhand_permission`, an internal tool on Croft's MCP server routed to Farmhand, which shows Croft's prompt.
- **Consequences:** one prompt style across Croft; needs the host to route an MCP tool to a sprout's sidecar.

### FH-3 Read the session store, never write it (Accepted 2026-11-29)
- **Context:** Farmhand needs a session list, titles and pins.
- **Decision:** read Claude Code's JSONL files read-only, with a cache index; Farmhand's own metadata (titles, pins) lives in its settings keyed by session id.
- **Consequences:** a Claude Code change to the store breaks only the list, not the chats; deleting from Farmhand's list only hides a session.

### FH-4 Profiles are Claude Code config folders (Accepted 2026-11-29)
- **Decision:** a profile is a name, an icon and a folder used as `CLAUDE_CONFIG_DIR`; default per field; sign-in stays in Claude Code.
- **Consequences:** history is per folder; Claude desktop shows only its own folder's sessions.

### FH-5 One process per active chat (Accepted 2026-11-29)
- **Decision:** idle chats have no process; a new message resumes the session.
- **Consequences:** low memory with many chats; a short resume delay on the first message after idle.

### FH-6 Window scope and two modes (Accepted 2026-11-29, Croft ADR-62)
- **Decision:** Farmhand belongs to the window and runs as a workbench or a companion; chats are pinned to (agent profile, project folder).
- **Consequences:** running agent tasks survive field switches; the host needs `scope = "window"`; Farmhand's companion counts against the live memory budget like any companion.

### FH-7 Isolation and explicit handoff (Accepted 2026-11-29, Croft ADR-62)
- **Decision:** a chat reaches only its own folder and its field's tools; moving work between profiles is a handoff the user confirms.
- **Consequences:** Personal and Work stay apart even in one window; handoffs are visible in both chats.

### FH-8 Claude Code only for now (Reaffirmed 2026-11-29)
- **Decision:** other agents (Aider and others) come later as adapters; no adapter work before Farmhand 1.0.
