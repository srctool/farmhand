---
tags: [farmhand, requirements]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 01 - Requirements

## Users

| User | Needs |
|---|---|
| **The author** | daily agent work in two setups (personal, work), seeing what the agent runs, reviewing changes in Graft |
| **A developer already on Claude Code** | a desktop chat that doesn't lock their sessions into another app |
| **A team member on a work account** | the work profile's MCP servers and settings, without mixing in personal ones |

## User stories

| ID | Story |
|---|---|
| US-1 | As a developer, I start a chat in the open project and see Claude's reply stream in. |
| US-2 | As a developer, I see each tool call as a short row I can open, so I know what the agent did. |
| US-3 | As a developer, I resume a Farmhand chat in my terminal with `claude --resume`, and a terminal chat shows in Farmhand. |
| US-4 | As a developer, I answer the agent's permission requests in Croft's prompt (once, this chat, deny). |
| US-5 | As the author, I switch between personal and work profiles, each with its own sessions and sign-in. |
| US-6 | As the author, my Work field opens Farmhand on the Work profile. |
| US-7 | As a developer, I see which folders, how much context, which connectors and which changed files a chat has. |
| US-8 | As a developer, I click a changed file and see its diff in Graft. |
| US-9 | As a developer, when the agent builds or runs the app, I watch the output live in Tend and can stop it. |
| US-10 | As a developer, I run several chats at once and see which one waits for me. |
| US-12 | As the author, a running chat keeps going when I switch from my Design field to my Work field. |
| US-13 | As a developer, I open Farmhand beside Tend as a companion and switch it back to the full workbench. |
| US-14 | As the author, I hand a compiled animation from a Personal chat to a Work chat in another repository. |
| US-11 | As a developer, I use `@` to mention files and `/` for Claude Code's commands and skills. |

## Functional requirements

| ID | Part | Requirement |
|---|---|---|
| FR-1 | chat | Find `claude` on `PATH` (or a set path), check its version, and explain what to do when it's missing or too old. |
| FR-2 | chat | Start a chat as a `claude` process in headless mode with `stream-json` input and output, in the project root, with the profile's `CLAUDE_CONFIG_DIR`. |
| FR-3 | chat | Stream assistant text as it arrives; render Markdown and code blocks. |
| FR-4 | chat | Show each tool use as one collapsed row (name, short input, result summary) that expands to the full input and result. |
| FR-5 | chat | Show plans and task lists as checklists that update. |
| FR-6 | chat | Route Claude Code's permission requests to Croft's permission prompt and return the answer. |
| FR-7 | chat | Stop a running turn; the chat stays resumable. |
| FR-8 | chat | Resume a session by id; continue with new messages. |
| FR-9 | chat | List sessions of the project for the current profile, grouped by day, with title, last activity and state (running, waiting, idle). |
| FR-10 | chat | Rename and pin sessions; keep these in Farmhand's own settings, never in Claude Code's files. |
| FR-11 | chat | Search session titles and text. |
| FR-12 | chat | Prompt box: multi-line, `@` file picker from the project, `/` commands and skills, attachments (files, images), model and effort menus, Send and Stop. |
| FR-13 | chat | Pass `croft mcp` to every session as an MCP server. |
| FR-14 | chat | Run several chats at once; badge the dock and mark the session that waits for the user. |
| FR-15 | session-panel | Environment: this computer, working folder, added folders; add a folder. |
| FR-16 | session-panel | Context: percent of the context window used, with a bar; compact on request. |
| FR-17 | session-panel | Connectors: the session's MCP servers with status, and ones needing sign-in marked. |
| FR-18 | session-panel | Outputs: files created or changed with lines added and removed; click opens the diff in Graft; Review in Graft opens all; Open file in Tend in the row menu. |
| FR-19 | profiles | List, add, rename and remove profiles (name, icon, config folder). |
| FR-20 | profiles | Switch profile from the session list or by key; a running chat keeps its profile. |
| FR-21 | profiles | Default profile per field. |
| FR-22 | profiles | Show sign-in status and account per profile; sign-in itself happens in Claude Code. |
| FR-23 | chat | With Tend on: tell Claude Code to use Tend's tools for builds, runs and logs; mirror other shell commands into Tend after they finish (both can be turned off). |
| FR-24 | chat | A Farmhand menu in the app menu and the switcher for profiles (Croft ADR-50, ADR-51). |
| FR-25 | chat | Window scope: chats keep running and visible across field and project switches (Croft ADR-62). |
| FR-26 | chat | Two modes, workbench and companion, switched with one button or `⌥⌘I`, keeping chats, scroll and drafts. |
| FR-27 | chat | Each chat pinned to (agent profile, project folder), shown on its tab; new chats use the field's default profile and the active project. |
| FR-28 | chat | Isolation: a chat's working folder is its project; other folders only when the user adds them; MCP tools limited to sprouts enabled for that project's field. |
| FR-29 | chat | Handoff: send chosen files and a note to another chat (another profile or folder); copy into the target project only after confirming the destination. |

## Non-functional requirements

| ID | Requirement |
|---|---|
| NFR-1 | First streamed text appears in the view within 100 ms of the sidecar receiving it. |
| NFR-2 | The session list for a project with 1,000 sessions opens in under 500 ms (cached index). |
| NFR-3 | A 2-hour chat (5,000 events) scrolls smoothly; the view keeps at most 300 rendered rows. |
| NFR-4 | Memory: views under 80 MB, sidecar under 40 MB, excluding `claude` itself. |
| NFR-5 | Farmhand never reads, stores or sends credentials; it never edits Claude Code's session files. |
| NFR-6 | Works on macOS, Windows and Linux with the Claude Code versions listed in Development. |
| NFR-7 | Keyboard-only use of every story; screen readers announce new assistant messages politely. |
| NFR-8 | No network access of its own: only `claude` talks to the network. |

## Acceptance checks

| ID | Check | Milestone |
|---|---|---|
| AC-1 | A chat started in Farmhand resumes with `claude --resume <id>` in a terminal with the same profile folder. | M1 |
| AC-2 | A chat started in the terminal appears in Farmhand's list within 2 seconds. | M1 |
| AC-3 | "Allow once" on a command lets it run once and asks again next time. | M1 |
| AC-4 | Switching to Work shows only Work's sessions; a new chat writes into `~/.claude-work`. | M1 |
| AC-5 | Clicking a changed file under Outputs opens its diff in Graft. | M2 |
| AC-6 | `flutter run` started by the agent shows in a Tend terminal tab and stops from there. | M2 |
| AC-7 | Two chats run at once; the waiting one is marked and the dock shows a badge. | M3 |
| AC-8 | A chat started in the Design field keeps running after switching the window to the Work field. | M2 |
| AC-9 | Farmhand moves from workbench to companion beside Tend and back, with the same chat and draft. | M2 |
| AC-10 | A Personal chat can't read a file in a Work project; a handoff copies a `.bonsai` into the Work repo only after confirming. | M3 |

## Out of scope

Other agent CLIs; API-key or Agent SDK modes; editing Claude Code's settings files; remote and cloud sessions; sharing chats.
