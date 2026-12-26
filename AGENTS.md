# Farmhand: instructions for coding agents

Farmhand is Croft's **agent chat sprout**: a chat with the user's own Claude Code, with profiles, a session panel and visible runs in Tend. Repository: `srctool/farmhand`, MPL-2.0, L3 (Croft ADR-49).

These instructions apply to every agent (Claude Code, Cursor, Copilot, …) and to people.

## 1. Design docs are the source of truth

The design is written **before** code, in the author's notes (the Obsidian vault "Software Engineer", `projects/farmhand/`). The notes are mirrored into [`docs/design/`](docs/design/00%20-%20Overview.md) by `scripts/sync-design-docs.py`: **read them there; never edit `docs/design/` by hand**, and never edit the vault. If a note is missing or out of date, say so and stop.

Before any task, read:
1. `00 - Overview.md`: scope and Done-when.
2. `07 - Decisions.md`: Farmhand's ADRs. **Accepted ones are binding.**
3. `06 - Roadmap.md`: what belongs to the current milestone and its numbered work items.
4. `01 - Requirements.md` (FR, NFR, AC ids), `02 - Architecture.md`, `03 - Protocol.md`, `04 - UI Specification.md`, `05 - Development.md`.
5. Croft's shared rules for every sprout: `projects/croft/04 - Sprout Development/` (Lifecycle, Repository Template, Conventions, Testing, CI and Release).

Rules:
- **Docs win over code.** If code disagrees with a note, the note is right unless you have found a real problem in it.
- **Gaps:** small ones become a *Ruling* in the ledger (§3); anything that changes the protocol, an ADR decision or the manifest's permissions: stop and ask.
- **Don't build ahead.** Only the current milestone's plan.

## 2. Architecture rules

| Rule | Source |
|---|---|
| Views never touch the OS; they go through the plugin API. No network in views | Croft ADR-18 |
| Nothing is written into the user's folders except through the host | Requirements (NFR) |
| Farmhand never stores a credential; Claude Code keeps its own login | Overview, Done when |
| Claude Code runs as a separate process (`claude`); never linked or bundled | Architecture |

## 3. How work is executed

Croft's git model applies to every sprout; the wording follows Bloom's `AGENTS.md` §3.

1. **One plan per milestone** in `plans/<milestone>.md` (M0 first), from the Roadmap's work items: tasks, source notes, files, tests, *Done when*. A plan is reviewed before coding.
2. **One task at a time:** read its notes, write tests first where it makes sense, implement, run the checks (§5), update `plans/progress.md`, open the PR (6), clean up after the merge (7), then **stop and report** (what changed, real test output, rulings, the PR link, what's next).
3. **Ledger** `plans/progress.md`: one line per state change, plus `Ruling:` lines (`what — why — cost if wrong`).
4. **Worktrees:** every task runs in its **own git worktree** on its own branch, cut from the **milestone branch** (`milestone/m<n>`, see 8), **inside the repository** under `.worktree/` (git-ignored): `git worktree add -b <type>/<task-id>-<slug> .worktree/<task-id>-<slug> origin/milestone/m<n>`. Never outside the repository. Nothing is edited or committed in the main checkout, and nothing is committed directly to `milestone/*`, `develop` or `main`.
5. **Commits** on the task's branch: Conventional Commits, `git commit -s`, one per task unless asked otherwise.
6. **Pull requests:** when the task is done and the checks pass, push the branch and open a **pull request to the milestone branch**: what changed, real test output, rulings, `Closes #<issue>`. The user reviews and merges, except that the Project Manager squash-merges a task PR into a milestone branch once its CI is green (the user's standing go-ahead).
7. **Clean up after every merge:** remove the task's worktree (`git worktree remove <path>`), delete its local and remote branch, and fast-forward the local milestone branch (`git fetch`). The main checkout stays on `develop`. No merged worktree is left behind.
8. **Branches:** the milestone branch is where the work happens, `develop` is where it is tested, and `main` changes only when a release is published.
   - **`milestone/m<n>`**: cut from `develop` when the milestone starts. Task PRs are **squash-merged** into it. Don't stack a task branch on another unmerged task branch.
   - **`develop`**: the default branch. When a milestone is done, one PR merges `milestone/m<n>` into `develop` with a **merge commit**, then the milestone branch is deleted.
   - **`main`**: one PR merges `develop` into `main` with a **merge commit** when a release is published; the tag goes on that merge commit.
   - Milestone branches are merged into `develop`, and `main` is updated, only on the user's go-ahead.
9. **Roles:** Developers implement and test. Git and GitHub work (commit, push, PR, CI, conflicts, merge, board, cleanup) is done by the Project Manager session. Nothing is merged without the user's explicit go-ahead. The one standing go-ahead is the squash-merge of a green task PR into a milestone branch (6); merges into `develop` or `main`, releases, tags, force-pushes, rebases and review-comment fixes each need the user's own yes.

## 4. Testing rules

- Tests named after the requirement they cover (`FR-3 …`).
- No network in unit tests; temp directories for anything on disk.
- Recorded `stream-json` sessions are scrubbed fixtures; a test fails if a fixture contains a token pattern.

## 5. Commands

| Task | Command |
|---|---|
| Rust checks | `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` |
| TypeScript | `pnpm install`, `pnpm lint`, `pnpm -r build` |
| Licences | `cargo deny check licenses bans sources` |
| Sync the design docs | `scripts/sync-design-docs.py --src <vault>/projects/farmhand` (or set `$FARMHAND_DESIGN_DOCS`) |
| Check they are current | `scripts/sync-design-docs.py --check` |
| Flags spike (real `claude`) | `spikes/m0-2-flags.sh` |

Before reporting a task done, all checks pass; report real output, failures included.

## 6. Code conventions

- Every source file starts with `SPDX-License-Identifier: MPL-2.0` and `Copyright (C) <year> Farmhand contributors`.
- Dependencies: Apache-2.0, MIT, BSD, ISC, MPL-2.0 only; say why in the PR.
- Comments explain *why*.

## 7. Current state

| | |
|---|---|
| Milestone | **M2 Panel and integrations**, released as 0.1.0 with M0, M1 and M4; hand checks in `plans/release-checks.md` |
| Next | What the hand checks find; M3's handoff (#34); Croft's follow-ups (srctool/croft#314) |
