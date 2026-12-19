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
- 2026-12-19 M1-4 (#4): `farmhand-core::store` lists a profile's sessions read-only with a JSON cache index and a change snapshot; tested on the `two-profiles` fixture and on the author's real stores (read-only, counts only).

Ruling: the project key is every non-ASCII-alphanumeric character turned into one `-`, and keys longer than 200 characters are cut by Claude Code and get a `-<hash>` suffix — both observed with Claude Code 2.1.351 (`é` gives one dash; a 309-character path gave a 200-character key plus `-i3t8aw`) — so long paths are matched by prefix and confirmed by the `cwd` inside the sessions — cost if wrong: a future Claude Code that changes the key breaks "sessions of this folder", not the all-sessions list.
Ruling: the cache is a JSON file (size and mtime per file), not SQLite as Architecture says — 1,000 sessions of metadata is small, a bundled SQLite is a C dependency, and NFR-2 is met (warm 1,000-session list about 32 ms in a debug build) — cost if wrong: swap the file for SQLite behind `Store` when the list needs queries or exceeds tens of thousands of sessions.
Ruling: the cold scan of a 1.5 GB store (139 sessions) takes 2.3 s in a release build (17 s in debug) — it reads every line once, then only changed files — so the sidecar must run it off the UI path and show the list as it fills (M1-9) — cost if wrong: a slow first open; a cheaper first pass (titles from the first lines only) can replace it.
Ruling: a session's title is a rename (`custom-title`), else the first line of the first non-meta user text, cut at 80 characters; Claude desktop's own titles stay out (private format, M0-5) — cost if wrong: titles differ from Claude desktop's until the archived reader lands.
Ruling: `serde_json` is added here as well as in M1-2 — both tasks start from `milestone/m1` and both need it — the second merge needs a trivial `Cargo.toml` and `Cargo.lock` conflict resolution (keep one entry) — cost if wrong: a few minutes for the Project Manager.
