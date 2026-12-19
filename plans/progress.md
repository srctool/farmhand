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
- 2026-12-19 M1-8 (#8): `farmhand-core::profiles` holds profiles, the shown one, the default per field, each profile's project folders, the `CLAUDE_CONFIG_DIR` rule and a sign-in status cache. F9 view deferred to M1-10.

Ruling: a profile's config folder cannot be edited after it is added (only name and icon) — the folder text is the sign-in's identity (M0-4); to move a profile the user adds a new one — cost if wrong: one extra step when a folder is renamed on disk.
Ruling: adding a profile needs an existing folder and refuses one already used, whether by the same text or the same real folder (`canonicalize`); only the stored text stays untouched — two profiles on one folder would share one login and one store — cost if wrong: a legitimate second profile on a symlinked folder is refused with a clear error.
Ruling: the account's email from `claude auth status` is kept in memory only, never in saved settings; organisation, plan and ids are dropped on parse — NFR-5 says no credentials and the email is personal data the settings do not need — cost if wrong: the profile list shows the account only after the first status check each run.
Ruling: `loggedIn` without `loginExpiresAt` is `Unverified`, and a failed chat marks the profile `SignedOut` until its status is forgotten — the M0-4 Work-folder case — cost if wrong: a healthy login with no expiry field shows as "unverified" instead of "signed in".
Ruling: the default profile for a field falls back to the first profile when none is set or it was removed — FR-21 needs a profile for every new chat — cost if wrong: new chats in a field without a default use the first profile, which may not be the one the user expects.
Ruling: the F9 view and the host settings storage are deferred to M1-10 and M1-5 (they need the sidecar and the host) — `ProfileSet::to_json`/`from_json` is the settings form they will store — cost if wrong: F9 lands later than the roadmap row implies.

- 2026-12-19 M1-4 (#4): `farmhand-core::store` lists a profile's sessions read-only with a JSON cache index and a change snapshot; tested on the `two-profiles` fixture and on the author's real stores (read-only, counts only).

Ruling: the project key is every non-ASCII-alphanumeric character turned into one `-`, and keys longer than 200 characters are cut by Claude Code and get a `-<hash>` suffix — both observed with Claude Code 2.1.351 (`é` gives one dash; a 309-character path gave a 200-character key plus `-i3t8aw`) — so long paths are matched by prefix and confirmed by the `cwd` inside the sessions — cost if wrong: a future Claude Code that changes the key breaks "sessions of this folder", not the all-sessions list.
Ruling: the cache is a JSON file (size and mtime per file), not SQLite as Architecture says — 1,000 sessions of metadata is small, a bundled SQLite is a C dependency, and NFR-2 is met (warm 1,000-session list about 32 ms in a debug build) — cost if wrong: swap the file for SQLite behind `Store` when the list needs queries or exceeds tens of thousands of sessions.
Ruling: the cold scan of a 1.5 GB store (139 sessions) takes 2.3 s in a release build (17 s in debug) — it reads every line once, then only changed files — so the sidecar must run it off the UI path and show the list as it fills (M1-9) — cost if wrong: a slow first open; a cheaper first pass (titles from the first lines only) can replace it.
Ruling: a session's title is a rename (`custom-title`), else the first line of the first non-meta user text, cut at 80 characters; Claude desktop's own titles stay out (private format, M0-5) — cost if wrong: titles differ from Claude desktop's until the archived reader lands.
Ruling: `serde_json` is added here as well as in M1-2 — both tasks start from `milestone/m1` and both need it — the second merge needs a trivial `Cargo.toml` and `Cargo.lock` conflict resolution (keep one entry) — cost if wrong: a few minutes for the Project Manager.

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
- 2026-12-19 M1-11 (#11): `farmhand-sidecar::meta::MetaStore` keeps rename, pin and hide per session id in Farmhand's own settings and overlays them on the store's list.

Ruling: a Farmhand rename beats Claude Code's own `custom-title`, which beats the first prompt — FR-10 wants the author's rename to win and never writes Claude Code's files — cost if wrong: a rename done in the terminal after a Farmhand rename is hidden until the Farmhand rename is cleared.
Ruling: "Delete from list" is a `hidden` flag, reversible, never a file deletion — FH-3 says deleting from Farmhand's list only hides a session — cost if wrong: hidden sessions pile up in the settings file until an "unhide" screen exists.
Ruling: the settings file is refused inside any Claude Code profile folder, and is written to a temporary file then renamed — NFR-5 (never write Claude Code's folders) and no half-written settings after a crash — cost if wrong: none; the caller passes the profile folders.
Ruling: titles become one trimmed line (control characters turn into spaces) of at most 120 characters — they appear in lists, tabs and the window title — cost if wrong: a very long deliberate title is cut.
Ruling: where the settings file lives is decided by the RPC layer (the host's settings API, M1-6 wiring); `MetaStore` only reads and writes a path it is given — the host API is not available here — cost if wrong: one small adapter later.
