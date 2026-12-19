# Contributing

Thanks for helping. Farmhand is designed in notes first: read [`AGENTS.md`](AGENTS.md) (it applies to people too) and the design docs in `docs/design/` before starting.

- **Discuss first.** Open an issue before a change that isn't already a task in the current milestone.
- **Branches and pull requests.** Branch from `main`, keep changes small, open a pull request. CI must pass on macOS, Windows and Linux.
- **Commits.** Conventional Commits (`feat(core): …`, `fix(chat): …`), each signed off for the [DCO](https://developercertificate.org/): `git commit -s`.
- **License headers.** Every source file starts with `SPDX-License-Identifier: MPL-2.0` and `Copyright (C) <year> Farmhand contributors`.
- **Dependencies.** Apache-2.0, MIT, BSD, ISC or MPL-2.0 only. Say why in the pull request. Claude Code is never linked or bundled; Farmhand runs it as a separate program (FH-1).
- **Checks before a pull request:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm lint`, `pnpm -r build`.
