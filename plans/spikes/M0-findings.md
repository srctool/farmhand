# M0 spike findings

Tested with Claude Code **2.1.351** on macOS. Re-run with `spikes/m0-2-flags.sh` (about 40 s, a handful of Haiku calls).

## M0-2 Flags (answers `02 - Architecture › Running Claude Code`)

| Design item | Result | Evidence |
|---|---|---|
| Start: `claude -p --input-format stream-json --output-format stream-json --verbose` | **Works.** One user message per stdin line: `{"type":"user","message":{"role":"user","content":[{"type":"text","text":"…"}]}}`. Output is one JSON object per line. `--verbose` is required with `stream-json`. | script, first block |
| Streaming text | **Works with `--include-partial-messages`**: `stream_event` lines (`message_start`, `content_block_delta` with `text_delta`, `message_stop`), then a complete `assistant` line, then `result`. Without the flag only complete `assistant` messages arrive. | `a.jsonl` |
| Echo of the user's message | `--replay-user-messages` re-emits it as a `user` line with a `uuid`. | `a.jsonl` |
| Resume: `--resume <id>` | **Works**; the session id stays the same. `--fork-session` makes a new id; `--session-id <uuid>` lets Farmhand choose the id up front. | script, resume line |
| Profile: `CLAUDE_CONFIG_DIR` | **Works.** `claude auth status` prints JSON (`loggedIn`, `authMethod`, `configDirectory`, `projectsDirectory`); an empty folder gives `loggedIn: false`. That is the sign-in status source for FR-19–FR-22. | script, last two lines |
| `--mcp-config` | **Works**; the server's tools appear as `mcp__<server>__<tool>`. Claude Code probes the server with `server/discover`, then `initialize`, `tools/list`. | `perm.log` |
| `--permission-prompt-tool mcp__croft__farmhand_permission` | **Works (FH-2 confirmed).** Claude Code calls the tool with `{tool_name, input, tool_use_id}`. The reply is a text content block holding JSON: `{"behavior":"allow","updatedInput":{…}}` or `{"behavior":"deny","message":"…"}`. Allow ran the command; deny blocked it, the tool result was `is_error: true` with our message, and `result.permission_denials` listed it. `--help` lists `--permission-prompts host|none` too; `--permission-prompt-tool` is named only in that option's help text, and is accepted. Needs `--permission-mode manual`; rules in the user's settings can pre-allow a command so no prompt happens (use `--setting-sources project` in tests). | script, permission lines |
| `--append-system-prompt` | **Works.** | script |
| Stop | **Works through stdin**: `{"type":"control_request","request_id":"…","request":{"subtype":"interrupt"}}` is acknowledged by a `control_response` (`subtype: success`); the running tool is rejected and the turn ends with a `result`. Killing the process is only the fallback. | script, interrupt lines |
| Session store layout | `<config folder>/projects/<project key>/<session id>.jsonl`. The key is the project path with **every `/`, `.`, `~` and space replaced by `-`** (observed; other characters untested) (`/private/tmp/x` → `-private-tmp-x`; `.claude` → `-claude`, so `/a/.claude/w` → `-a--claude-w`; `~` and spaces too). | store listing under `~/.claude/projects` |
| Store line kinds | Far more than chat: `user`, `message`, `queue-operation`, `last-prompt`, `file-history-snapshot`, `api-request-*`, `session-owner` (holds account ids), `cost-state`, … The reader must skip unknown kinds (`farmhand-store-read-unknownFormat` stays non-fatal) and must never copy `session-owner` lines into cache or logs (NFR-5). | one session file |
| Minimum version | **Not determined.** Only 2.1.351 is installed. Recorded as "2.1.351, tested". The nightly job should add an older pin. | — |

Other facts for M1:
- `system/init` carries `cwd`, `session_id`, `tools`, `model`, `permissionMode`; `system/hook_*` and `commands_changed` lines also appear, and hooks write the user's own context into the stream. Treat the stream as private; never log it whole.
- The final `result` line has `session_id`, `stop_reason`, `usage`, `total_cost_usd`, `permission_denials`.
- A `rate_limit_event` line appears; it is not a chat event (map to `unsupported`).

## M0-3 Latency (NFR-1: first text in the view within 100 ms of the sidecar receiving it)

`cargo test -p fake-claude --test latency -- --nocapture`: `fake-claude` stamps each line, a relay thread plays the sidecar (parse, wrap as a JSON-RPC notification), a second `fake-claude --fake-echo` plays the host, a view thread reads and computes the age. Every hop is a real OS pipe.

Result on the author's Mac, 20 rounds, 180 events: **p50 21 µs, p95 523 µs, max 3 ms.** The budget is 100 000 µs. Not measured: the real Croft host and a webview, which do not exist yet; re-measure in M1. The sidecar's own share is negligible, so a miss would come from the host or the view.

## M0-1 Does the Claude desktop Code tab list a headless session?

**Pending.** A session was created with `claude -p … --session-id 0f4a9c1e-7b2d-4e6a-9c3b-5d8e1a2b3c4d` in the Farmhand folder, first message "Farmhand M0-1 spike marker: reply with exactly the word pong". The author checks whether it appears in Claude desktop's Code tab for that folder. Result to be filled in.
