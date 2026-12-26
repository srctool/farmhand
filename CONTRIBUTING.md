# Contributing

Thanks for helping. Farmhand is designed in notes first: read [`AGENTS.md`](AGENTS.md) (it applies to people too) and the design docs in `docs/design/` before starting.

- **Discuss first.** Open an issue before a change that isn't already a task in the current milestone.
- **Branches and pull requests.** Branch from `main`, keep changes small, open a pull request. CI must pass on macOS, Windows and Linux.
- **Commits.** Conventional Commits (`feat(core): …`, `fix(chat): …`), each signed off for the [DCO](https://developercertificate.org/): `git commit -s`.
- **License headers.** Every source file starts with `SPDX-License-Identifier: MPL-2.0` and `Copyright (C) <year> Farmhand contributors`.
- **Dependencies.** Apache-2.0, MIT, BSD, ISC or MPL-2.0 only. Say why in the pull request. Claude Code is never linked or bundled; Farmhand runs it as a separate program (FH-1).
- **Checks before a pull request:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm lint`, `pnpm -r build`.

## Releasing

Farmhand follows Bloom's release flow (`AGENTS.md` §3.8 for the branches). Only the maintainer decides to release; the steps:

1. The milestones are merged into `develop` (one merge-commit PR each, in order). `CHANGELOG.md` gets a section for the version, and `sprout.toml` `version` is bumped, in one `chore(release): prepare <version>` PR into `develop`.
2. One PR merges `develop` into `main` with a **merge commit** ("Release <version>").
3. The tag `v<version>` goes on that merge commit. `.github/workflows/release.yml` then packs one unsigned `.sprout` per target (macOS arm64, Windows x64, Linux x64) with `scripts/pack-sprout.py`, checks the package, validates the unpacked sprout with Croft's `sprout validate`, and creates a **draft** GitHub release with the packages, `SHA256SUMS` and the changelog section as notes. The tag must equal `v` + the manifest's `version`; a tag with a `-` in it (`1.0.0-rc.1`) makes a pre-release.
4. The maintainer publishes the draft by hand. The files are unsigned until Croft can sign; Croft warns and asks before installing one.

Croft installs the file that matches the machine, so the `.sprout` is each system's installer. The Linux sidecar needs glibc 2.35 (Ubuntu 22.04) or newer. Keep-awake (FR-32) and reading Claude desktop's archived chats work on macOS only. There is no build for Intel Macs or for arm64 Windows and Linux yet.

A manual run of the workflow (`workflow_dispatch`) packs and validates but creates no release; the packages stay as workflow artifacts. Locally: `pnpm run build`, `cargo build --release -p farmhand-sidecar`, then `python3 scripts/pack-sprout.py pack --triple <triple> --sidecar <binary> --out dist-sprout`.
