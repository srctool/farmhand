---
tags: [farmhand, development]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 05 - Development

Shared setup, conventions, testing and release: Repository Template, Conventions, Testing, CI and Release. This note adds Farmhand's specifics.

## Repository

```
farmhand/
├── sprout.toml
├── crates/
│   ├── farmhand-core/        claude, stream, store, profiles, outputs
│   ├── farmhand-sidecar/     RPC, chats, permission bridge
│   └── fake-claude/          a test binary that replays recorded stream-json sessions
├── views/
│   ├── shared/               message renderer, tool rows, strings
│   ├── sessions/
│   ├── chat/
│   └── session-panel/
├── protocol/schema/
└── tests/
    ├── fixtures/streams/     recorded stream-json sessions (scrubbed)
    ├── fixtures/stores/      sample profile folders with JSONL sessions
    └── e2e/
```

## Manifest essentials

```toml
id = "srctool.farmhand"
name = "Farmhand"
license = "MPL-2.0"

[[parts]]
id = "chat"
required = true
memory = { views = "60MB", sidecar = "30MB" }

[[parts]]
id = "session-panel"

[[parts]]
id = "profiles"

[interfaces]
recommends = ["scm", "terminal", "devices"]

[sidecar]
keepAlive = "while-running"     # stays live while any chat runs

[permissions]
process = ["claude"]
fs = ["project:read", "path:~/.claude*:read"]
env = ["CLAUDE_CONFIG_DIR"]
```

## Supported Claude Code versions

Pinned after spike M0-2: the minimum version that has every flag in [Architecture › Running Claude Code](02%20-%20Architecture.md). CI tests the minimum and the latest. A nightly job installs the newest Claude Code and runs the recorded-session suite against it, so a breaking change in `stream-json` is caught within a day.

## The fake `claude`

`fake-claude` is a small binary that behaves like `claude -p --output-format stream-json` by replaying a recorded session, and records what it was sent. Tests point Farmhand at it with `FARMHAND_CLAUDE=path/to/fake-claude`. It lets every level run without a network, an account or a real model.

| Fixture | Used for |
|---|---|
| `streams/simple-reply.jsonl` | FR-3 streaming |
| `streams/tool-edit-bash.jsonl` | FR-4 tool rows, FR-18 outputs |
| `streams/permission-ask.jsonl` | FR-6 permission bridge |
| `streams/plan-tasks.jsonl` | FR-5 |
| `streams/exit-midway.jsonl` | error handling |
| `stores/two-profiles/` | FR-9, FR-20, AC-4 |

Recording: `sprout dev --record` with a real `claude` and a throwaway account; a scrubber replaces names, emails, paths and tokens; a test fails if a fixture contains a token pattern.

## Risky areas and what must be tested

| Area | Must cover |
|---|---|
| `stream-json` parsing | every event kind; unknown kinds become `unsupported`; partial lines across reads |
| Session store | non-ASCII and very long project paths; a session file being written while read; 1,000 sessions |
| Permission bridge | once, this chat, deny; a request after the chat stopped is denied; two chats asking at once |
| Profiles | missing folder; folder shared by two profiles refused; switching while a chat runs |
| Process lifecycle | Stop during a tool call; `claude` crashing; Farmhand frozen and restored with a running chat |
| No credentials | a test scans Farmhand's settings, cache and logs after a run for token patterns |

## Everyday commands

| Command | Does |
|---|---|
| `pnpm dev` | views + sidecar on the fake host, using `fake-claude` by default |
| `FARMHAND_CLAUDE=$(which claude) pnpm dev` | the same with the real Claude Code |
| `cargo test -p farmhand-core` | codec, store and profiles tests |
| `pnpm e2e` | stories US-1–US-7 with `fake-claude` |
