# M0-4 to M0-6 spike findings

Tested with Claude Code **2.1.351** and Claude desktop on macOS, 2026-12-19. Scripts: `spikes/m0-4-signin.sh`, `spikes/m0-5-archived.py`.

## M0-4 Sign-in reuse (decides FR-22, profile setup, FH-10)

**Yes, an existing folder's sign-in is reused, but only when `CLAUDE_CONFIG_DIR` is spelled exactly as it was when the user signed in.** Claude Code keeps the login in the macOS keychain under a service name that carries a hash of that string: the default folder uses `Claude Code-credentials`, any `CLAUDE_CONFIG_DIR` value uses `Claude Code-credentials-<hash>`.

| Spelling | `claude auth status` | Chat |
|---|---|---|
| variable **unset** (default `~/.claude`) | `loggedIn: true` | works (`pong`) |
| variable set to `~/.claude` (the same folder, spelled out) | `loggedIn: false` | `Not logged in · Please run /login` |
| the same custom folder with a trailing `/` | `loggedIn: false` | (not run) |
| the custom folder, exact string it was signed in with | `loggedIn: true` at first | see below |

Consequences for Farmhand:
1. The default profile must run with the variable **unset**, as `02 - Architecture` already says. Never "normalise" the default folder into an explicit path.
2. A custom profile's folder string is part of its sign-in. Store it exactly as the user typed it, pass it byte for byte, never canonicalise (no trailing slash, no `~` expansion differences, no symlink resolution).
3. **`loggedIn: true` is not proof the chat will work.** The Work folder reported `loggedIn: true` with `loginExpiresAt` absent, yet its chat failed with "Failed to authenticate: this login reached its time limit and cannot be renewed". Right after that failed chat, `auth status` for the same folder flipped to `loggedIn: false`. So the sign-in indicator (FR-19–FR-22) should treat a missing `loginExpiresAt` as "unverified" and treat the `farmhand-claude-auth-signedOut` error from a real chat as authoritative, then re-check status.
4. Signing a profile in again is the user's step in Claude Code (`CLAUDE_CONFIG_DIR=<folder> claude auth login`); Farmhand only shows the state and a hint (FH-1, NFR-5).

**Side effect to know about:** the Work folder's login was already past its limit (the chat error says so), but my test chat is what made `auth status` show it as signed out. The author needs to sign in to the Work folder again before using it.

## M0-5 Where Claude desktop keeps "archived" sessions (decides FR-36, FH-17)

Found and readable.

- Location: `~/Library/Application Support/Claude/claude-code-sessions/<account id>/<org id>/local_<id>.json`, one JSON file per session, plus `deleted_*` entries (43 here) for removed ones.
- Archive state: `"isArchived": true` with `"archiveSetAtMs"` (46 of 73 records here; every archived record has the timestamp). Also `isStarred`, `title`, `titleSource`, `cwd`, `createdAt`, `lastActivityAt`, `model`, `permissionMode`.
- Link to Claude Code's store: `cliSessionId` is the id of `<config folder>/projects/<key>/<id>.jsonl`. All 73 records resolved to a JSONL under `~/.claude*`.
- Scope: one folder per signed-in Claude desktop account (one here). It knows nothing about a second account that desktop is not signed in to, so **"Archived" in Farmhand can only come from this file for the account desktop uses**; sessions of other profiles need Farmhand's own archive flag in its settings.
- Caveats: the format is Claude desktop's private, undocumented, and has 100+ keys, many holding personal data (titles, paths, prompts, branch names, connector state). Read it only for `isArchived`, `archiveSetAtMs`, `cliSessionId`, `title`, `cwd`; never copy other keys into Farmhand's cache or logs. Needs an `fs` read permission on a path outside the project and profile folders, which `05 - Development`'s permission list does not have yet (a manifest change: needs the user's approval before M1).
- Farmhand must treat the file as optional: missing, unreadable or unknown shape means the Archived section shows only Farmhand's own archive flags.

Incidental M0-1 evidence: Claude desktop's records contain **neither** headless spike session (`0f4a9c1e…`, `9a86ac33…`), so desktop's own index does not register sessions started by `claude -p`. Whether its Code tab still lists them by scanning `~/.claude/projects` needs a look at the UI. **M0-1 stays pending.**

## M0-6 Background `claude remote-control` stays up and shows in Claude Duet

**Pending, not run.** `claude remote-control --help` shows: `--name`, `--spawn same-dir|worktree|session`, `--permission-mode`, `--continue`/`--session-id` to reattach (recorded within about 4 hours), `--settings`, and it takes the folder from the working directory. Starting it makes a session reachable from claude.ai/code and the Claude mobile app, so it needs the author's go-ahead. Plan: start it from a scratch folder in the default profile, with `--permission-mode plan`, detached with no terminal, check it stays up for 5 minutes and survives its parent shell exiting, ask the author whether it shows in Claude Duet, then stop it.
