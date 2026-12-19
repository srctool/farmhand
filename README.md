# Farmhand

Farmhand is [Croft](https://github.com/srctool/croft)'s agent chat sprout: a chat with your own **Claude Code**. Every chat is a normal Claude Code session that resumes in the terminal; personal and work **profiles** are Claude Code config folders; a session panel shows environment, context, connectors and outputs; builds the agent starts run visibly in Tend. Farmhand never stores a credential.

> **Status:** M0 Spikes. Nothing runs yet. Farmhand builds against Croft's plugin API v0 and runs on the fake host until Croft's L2.

- Design: [`docs/design/`](docs/design/00%20-%20Overview.md) (mirrored from the author's notes)
- Plans and spike findings: [`plans/`](plans/)
- How to contribute: [`CONTRIBUTING.md`](CONTRIBUTING.md); instructions for coding agents: [`AGENTS.md`](AGENTS.md)

## Layout

| Path | Holds |
|---|---|
| `sprout.toml` | the manifest: parts, permissions, sidecar |
| `crates/farmhand-core` | claude, stream codec, session store, profiles, outputs |
| `crates/farmhand-sidecar` | JSON-RPC over stdio, chat lifecycle, permission bridge |
| `crates/fake-claude` | a test binary that replays recorded `stream-json` sessions |
| `views/` | `sessions`, `chat`, `session-panel`, and `shared` code |
| `protocol/` | methods and events (TypeScript) and their JSON Schemas |
| `spikes/` | scripts that answer M0's questions against the real `claude` |
| `tests/` | fixtures (scrubbed recorded sessions, sample stores) and end-to-end tests |

## License

[MPL-2.0](LICENSE). The names and icons are covered by [`TRADEMARKS.md`](TRADEMARKS.md). "Works with Claude Code"; not affiliated with Anthropic.
