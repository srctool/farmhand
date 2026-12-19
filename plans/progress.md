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
