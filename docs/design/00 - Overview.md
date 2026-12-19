---
tags: [farmhand, overview]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# Farmhand

> [!NOTE]
> **One sentence**
> **Farmhand** is Croft's agent chat sprout: a chat with the user's own **Claude Code**, where every chat is a normal Claude Code session that resumes in the terminal, with personal and work **profiles**, a session panel, and runs that happen visibly in Tend.

> [!NOTE]
> **Status**
> Design ready for development. First sprout to join Croft (**L3**, Croft ADR-49). Repository: `srctool/farmhand`, MPL-2.0. Summary in Croft: Farmhand. Mockup: [Farmhand page](https://claude.ai/artifact/K9JfSHbLPCuiBt3TVjUdpJ#page-farmhand).

## Why

The author works through Claude Code every day with two setups (personal and work). In the terminal, runs and logs are hidden inside the chat, sessions are hard to find, and switching setups means juggling `CLAUDE_CONFIG_DIR`. Farmhand puts the chat inside Croft, beside the code (Tend), the changes (Graft) and the devices (Greenhouse), without taking over Claude Code's login or storage.

## Scope

| In (1.0) | Out |
|---|---|
| chat with Claude Code in a project; sessions per project and profile; resume | its own model client or API keys |
| tool calls, plans, tasks and permission requests shown in Croft's style | showing diffs (Graft does) or editing files by hand (Tend does) |
| session panel: environment, context, connectors, outputs | other agent CLIs (adapters later) |
| profiles as Claude Code config folders; default per field | remote and cloud sessions (later, Croft ADR-58) |
| Croft's MCP tools passed to every session; runs in Tend | |

## Doc set

Follows Croft's sprout lifecycle.

| Note | Holds |
|---|---|
| [Requirements](01%20-%20Requirements.md) | users, user stories, FR and NFR, acceptance checks |
| [Architecture](02%20-%20Architecture.md) | views, sidecar, Claude Code integration, storage, permissions |
| [Protocol](03%20-%20Protocol.md) | sidecar methods and events, the permission bridge, interfaces |
| [UI Specification](04%20-%20UI%20Specification.md) | screens, states, keys, menus |
| [Development](05%20-%20Development.md) | repository, the fake `claude`, fixtures, tests |
| [Roadmap](06%20-%20Roadmap.md) | milestones M0–M3 with work items, risks |
| [Decisions](07%20-%20Decisions.md) | Farmhand's own ADRs |

## Done when (1.0)

- [ ] A week of the author's agent work happens in Farmhand with both profiles.
- [ ] A chat from Farmhand resumes with `claude --resume`, and a terminal chat appears in Farmhand.
- [ ] A build the agent starts shows live in Tend and can be stopped there.
- [ ] Farmhand never stores a credential.
