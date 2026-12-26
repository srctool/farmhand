---
tags: [farmhand, protocol]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 03 - Protocol

Methods and events between Farmhand's views and `farmhand-sidecar`. Schemas in the repo's `protocol/schema/`. Conventions and error ranges: Conventions.

## Setup and profiles

| Method | Request | Result |
|---|---|---|
| `farmhand.check` | `{}` | `{ claudePath, version, supported, minimum }` |
| `farmhand.profiles.list` | `{}` | `{ profiles: [{ id, name, icon, folder, signedIn, account }], current }` |
| `farmhand.profiles.add` | `{ name, icon, folder }` | `{ profile }` |
| `farmhand.profiles.update` | `{ id, name?, icon? }` | `{ profile }` |
| `farmhand.profiles.remove` | `{ id }` | `{}` (never deletes the folder) |
| `farmhand.profiles.switch` | `{ id }` | `{ current }` |
| `farmhand.profiles.status` | `{ id }` | `{ signedIn, account, checkedAt }` |

## Sessions

| Method | Request | Result |
|---|---|---|
| `farmhand.sessions.list` | `{ root, profileId, query?, cursor? }` | `{ sessions: [{ id, title, pinned, lastActivity, state }], cursor }` |
| `farmhand.sessions.get` | `{ profileId, id, fromEvent?, count? }` | `{ events: [ChatEvent], total }` |
| `farmhand.sessions.rename` | `{ id, title }` | `{}` |
| `farmhand.sessions.pin` | `{ id, pinned }` | `{}` |

| Event | Payload |
|---|---|
| `farmhand.sessions.changed` | `{ root, profileId }`: the store changed (a terminal chat, a new message) |

## Chats

| Method | Request | Result |
|---|---|---|
| `farmhand.chat.start` | `{ root, profileId, message: UserMessage, model?, effort? }` | `{ chatId, sessionId }` |
| `farmhand.chat.send` | `{ chatId \| sessionId, message: UserMessage }` | `{ chatId }` (resumes if idle) |
| `farmhand.chat.stop` | `{ chatId }` | `{}` |
| `farmhand.chat.context` | `{ chatId }` | `{ usedTokens, windowTokens, percent }` |
| `farmhand.chat.compact` | `{ chatId }` | `{}` |
| `farmhand.chat.outputs` | `{ chatId }` | `{ files: [{ path, created, adds, dels }] }` |
| `farmhand.chat.connectors` | `{ chatId }` | `{ servers: [{ name, status, needsSignIn, tools }] }` |

`UserMessage`: `{ text, attachments: [{ kind: "file"\|"image", path }], mentions: [path] }`.

| Event | Payload |
|---|---|
| `farmhand.chat.event` | `{ chatId, event: ChatEvent }` |
| `farmhand.chat.state` | `{ chatId, state: "starting"\|"running"\|"waiting"\|"idle"\|"exited", exitCode? }` |

`ChatEvent` (Farmhand's model, mapped from `stream-json`):

| `kind` | Fields |
|---|---|
| `user` | `text`, `attachments` |
| `textDelta` | `messageId`, `text` |
| `text` | `messageId`, `markdown` (the completed message) |
| `toolUse` | `id`, `name`, `input`, `summary` |
| `toolResult` | `id`, `ok`, `summary`, `output` (truncated, full on request) |
| `plan`, `tasks` | `items: [{ text, done }]` |
| `permission` | `requestId`, `tool`, `input`, `summary` |
| `usage` | `inputTokens`, `outputTokens`, `contextPercent` |
| `unsupported` | `raw` (shown as a small row, never fatal) |

## Modes and handoff

| Method | Request | Result |
|---|---|---|
| `farmhand.mode.set` | `{ mode: "workbench"\|"companion" }` | `{}` |
| `farmhand.handoff.prepare` | `{ fromChatId, files: [path], note }` | `{ handoffId }` |
| `farmhand.handoff.send` | `{ handoffId, to: { chatId } \| { profileId, root }, destination }` | `{ chatId, copied: [path] }` (asks the user first) |

## Permission bridge

| Step | |
|---|---|
| 1 | Claude Code calls the MCP tool `farmhand_permission` (via `croft mcp`) with the tool name and input. |
| 2 | The host routes it to Farmhand's sidecar, which emits `permission` on the chat and asks the host to show its permission prompt (Croft H18) with Farmhand's wording. |
| 3 | The user picks **Allow once**, **Allow for this chat** or **Deny**; the sidecar remembers "this chat" answers per tool and input pattern. |
| 4 | The tool returns allow or deny to Claude Code in the format its permission-prompt tool expects (confirm in M0-2). |

Rules the user saved in Claude Code's own settings still apply first; Farmhand only sees what Claude Code asks.

## Interfaces

| Interface | Role |
|---|---|
| `scm` (from Graft) | used: line counts for Outputs; open diffs |
| `terminal` (from Tend) | used: run in Tend (Croft ADR-59) |
| `devices` (from Greenhouse) | used: the companion shows beside Farmhand |

## Errors

| Code | Number | Meaning |
|---|---|---|
| `farmhand-claude-find-notFound` | -32010 | no `claude` |
| `farmhand-claude-version-tooOld` | -32011 | below minimum |
| `farmhand-claude-auth-signedOut` | -32012 | profile not signed in |
| `farmhand-chat-run-exited` | -32013 | process ended |
| `farmhand-profile-folder-missing` | -32014 | profile folder doesn't exist |
