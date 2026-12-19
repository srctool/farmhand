# Progress ledger

One line per state change; `Ruling:` lines are `what — why — cost if wrong`.

- 2026-12-19 M0 task `chore/m0-scaffold` started (worktree `.worktree/m0-scaffold`).
- 2026-12-19 Scaffold written; fmt, clippy, tests, biome, build, cargo-deny and the design-docs check pass locally.
- 2026-12-19 M0-2 flags spike done against Claude Code 2.1.351; findings in `plans/spikes/M0-findings.md`.
- 2026-12-19 M0-3 latency spike done: p95 well under 100 ms through two real pipes (see findings).
- 2026-12-19 M0-1 desktop-listing spike: session prepared, waiting for the author to open Claude desktop.

Ruling: no Croft git dependencies in the M0 scaffold — nothing calls the plugin API before M1, and a pinned tag would break `cargo deny` and offline builds for no gain — cost if wrong: add the two lines to `farmhand-sidecar`'s Cargo.toml and `allow-git` to `deny.toml` in M1.
Ruling: spike findings live in `plans/spikes/M0-findings.md` — the vault is read-only for agents, so `07 - Decisions` cannot be edited from here — cost if wrong: one copy-paste by the author.
Ruling: M0-3 measures the sidecar-side hops with a second `fake-claude --fake-echo` as the host stand-in — the fake host (`sprout dev`) is not installed here and Croft L2 does not exist — cost if wrong: re-measure through the real host in M1; the 100 ms budget leaves four orders of magnitude of room.
Ruling: the minimum Claude Code version is recorded as "2.1.351, the only version tested" — one version is installed and older ones are not downloadable from here — cost if wrong: a user on an older version sees a missing flag; the nightly matrix in CI should add an older pin in M1.
Ruling: the spike runs used the author's real default profile (`~/.claude`) with `--model haiku` in scratch folders — a throwaway account does not exist and the author allowed the real CLI — cost if wrong: a few extra sessions named after scratch folders in the author's history.
Ruling: fixtures are hand-built from the real event shapes, not raw recordings — raw streams carry the user's hook output, plugin lists and account ids, which a scrubber could miss — cost if wrong: the codec in M1-2 may meet fields the fixtures lack; re-record with `sprout dev --record` then.
Ruling: CI runs the Rust checks with the `stable` toolchain via `dtolnay/rust-toolchain`, as Bloom does — local `cargo` here is a broken rustup shim, so checks ran through the toolchain's own `cargo` — cost if wrong: none for CI.
- 2026-12-19 M0-4 sign-in reuse and M0-5 archived storage answered; findings in `plans/spikes/M0-4-6-findings.md`. M0-6 waits for the author's go-ahead to start `claude remote-control`.

Ruling: the sign-in check is advisory and a failed real chat is authoritative — `auth status` said `loggedIn: true` for a login that could not be renewed — cost if wrong: a stale green dot until the first chat fails.
Ruling: never canonicalise a profile's folder string — the keychain entry is keyed by a hash of the exact `CLAUDE_CONFIG_DIR` text, and a trailing slash signs the user out — cost if wrong: a profile that looks signed out for no visible reason.
Ruling: Archived reads Claude desktop's `claude-code-sessions` records read-only and only five keys, and is optional — the format is private and holds personal data — cost if wrong: Archived shows only Farmhand's own flags until the reader is updated.
Ruling: M0-5 needs one more `fs` read path outside the project and profile folders — it is a manifest permission change, so it is not added here and waits for the author's approval — cost if wrong: M1's Archived work item is blocked until it is decided.
- 2026-12-19 M1-2 (#2): `farmhand-core::stream` decodes stream-json lines to Protocol `ChatEvent`s plus runner frames, encodes user messages and interrupts; checked against the five fixtures and three real recorded streams (0 unsupported lines).

Ruling: the codec returns `Frame` (Event, Init, Result, Control, Ignored) instead of adding session and turn-end kinds to Protocol's `ChatEvent` — the runner needs the session id and end of turn, but `ChatEvent` is the protocol and changing it needs the author — cost if wrong: if the author wants those as chat events, map `Frame::Init`/`Result` to new kinds in the sidecar.
Ruling: hook output, status, task_*, post-turn summaries, thinking and `rate_limit_event` lines are dropped, not shown as `unsupported` — they echo the user's context or account usage and are noise in the chat; only truly unknown kinds are kept, cut to 2 KiB — cost if wrong: a useful new line type stays invisible until named in the codec.
Ruling: `TodoWrite` becomes `tasks` and `ExitPlanMode` becomes `plan`, replacing their `toolUse` rows — FR-5 wants checklists, not tool rows — cost if wrong: the raw tool row is gone; restore it by also emitting `toolUse`.
Ruling: file attachments and `@` mentions are sent as `@path` text, images are refused until M3-2 — Claude Code reads `@path` in prompts, and image blocks need reading and encoding files — cost if wrong: attachments cannot carry images before M3-2.
Ruling: `serde_json` (no derive) is the only new dependency — avoids a hand-written JSON parser and the Unicode-3.0 exception derive macros would need (`cargo deny` passes) — cost if wrong: untyped `Value` access; move to derive plus the exception if the protocol types get large.

- 2026-12-19 M1-1 (#1): `farmhand-core::claude` finds `claude` (setting, `$FARMHAND_CLAUDE`, `PATH`) and checks its version; `fake-claude --version` added. F8 view deferred to M1-10 (see Ruling).

Ruling: M1-1 delivers the core only; the F8 screen waits for the chat view (M1-10) — a view needs the sidecar's `farmhand.check` method, which arrives with M1-5 — cost if wrong: F8 lands a few tasks later than the roadmap row implies.
Ruling: a configured `claude` path that does not exist is an error, never a fallback to `PATH` — the user chose that binary on purpose — cost if wrong: a typo in settings blocks chats until fixed instead of silently using another install.
Ruling: no `thiserror`; `ClaudeError` implements `Display` and `Error` by hand — avoids the Unicode-3.0 licence exception in `deny.toml` for one small enum — cost if wrong: more boilerplate per error type; adopt `thiserror` with the exception if error enums multiply.
- 2026-12-19 M1-5 (#5): `farmhand-sidecar::chat::ChatManager` starts, sends to, resumes and stops chats, one `claude` process per active chat; `farmhand-core::claude::ChatCommand` builds the argv and environment. Tested against `fake-claude` and once against the real `claude` (Haiku round trip and resume). The Croft RPC wiring is not part of this task (see Ruling).

Ruling: M1-5 delivers the runner as a plain library (threads, channels, `Notice`s) and does not add the Croft SDK crates or the JSON-RPC loop — the SDK is async and its exact API needs the fake host (`sprout dev`), which is not installed here; the runner is the part with the logic, and the loop only maps `Notice` to `farmhand.chat.event` and `.state` — cost if wrong: a follow-up task (RPC wiring) before M1-6 and the views can run; I will add it as the first step of M1-6 unless told otherwise.
Ruling: a chat is a session plus, only during a turn, a process: on `result` the runner closes stdin, `claude` exits, the chat is `idle`; the next message resumes with `--resume` — FH-5 (idle chats hold no process); verified with the real `claude` — cost if wrong: a short resume delay on the first message after idle.
Ruling: new chats get a session id from Farmhand (`--session-id <uuid>`, M0-2) so the chat and the session are linked before `init` — cost if wrong: none seen; a `claude` that rejects the flag needs the id read from `init` instead.
Ruling: stop writes an interrupt on stdin and kills the process after 3 s if the turn has not ended; a killed turn reports `exited`, a finished one `idle` — M0-2 showed the interrupt works; the kill is only the fallback — cost if wrong: a stuck `claude` takes up to 3 s to go away.
Ruling: the process inherits the environment and only sets or removes `CLAUDE_CONFIG_DIR` — wiping it would drop `PATH`, `HOME` and proxy settings that `claude` needs — cost if wrong: a stray `CLAUDE_*` variable in Farmhand's own environment reaches the chat.
Ruling: the runner emits the `user` event itself when a message is sent — `claude` is not run with `--replay-user-messages`, so the chat log would otherwise lack the user's side — cost if wrong: a duplicate row if the flag is added later.
Ruling: the stderr tail (last 20 lines, 500 characters each) is attached to `exited` states only — Architecture › Errors (`farmhand-chat-run-exited` shows the last stderr lines) — cost if wrong: stderr may hold a path or a name; it is shown to the user only and never logged or stored.
Ruling: `fake-claude` now waits for the first stdin line before it answers, holds before the `result` line (`--fake-hold`) and can honour an interrupt (`--fake-interrupt-ok`); every option also exists as an environment variable because Farmhand builds the real argv — cost if wrong: none for production code.
