<!-- Template for a task spec. Copy it, fill every section, delete these comments. One spec per issue. -->

# <Title>

| | |
|---|---|
| Issue | srctool/farmhand#<number> |
| Milestone | <milestone/m<n>> |
| Plugin API | <none, or the version Farmhand targets: ^0.x → ^0.y> |

## Goal
<What is true afterwards that is not true now, in one or two sentences. Name the requirement (FR-xx or AC-xx) it serves.>

## Scope
**In:**
- <…>

**Out:**
- <What this task does not do, and where it goes instead.>

## Contract impact
<Does the plugin API, the protocol note, an ADR or the manifest's permissions change? Croft bumps the plugin API first; Farmhand follows in its own change. A new permission or `fs` path, or a protocol or ADR change, needs Wiki's yes before any code. If nothing changes, write "none".>

## Credentials
<Farmhand never stores or handles a credential; Claude Code keeps its own login. Write "none" or say what is touched and why it is not one.>

## Dependencies
<None, or each new one with its licence (Apache-2.0, MIT, BSD, ISC, MPL-2.0 only) and why it is needed.>

## Acceptance
- [ ] <A checkable statement, in the user's terms>
- [ ] <Tests named after the requirement they cover (`FR-3 …`); no network in unit tests; fixtures scrubbed of tokens>

## Checks
- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `pnpm install --frozen-lockfile`, `pnpm exec biome ci .`, `pnpm -r build`, `pnpm -r test`
- [ ] `cargo deny check licenses bans sources`
- [ ] Not runnable here, left to CI or to Wiki: <a real Croft host, a real `claude`, macOS or Windows by hand, hardware>

## Hand-back
`Ready for PM: #<number>, .worktree/<task-id>-<slug>`
