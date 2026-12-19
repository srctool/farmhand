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
