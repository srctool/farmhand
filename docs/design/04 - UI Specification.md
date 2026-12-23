---
tags: [farmhand, ui]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 04 - UI Specification

Look: Croft's Material skin in Atom One colors at Compact density (Croft ADR-37). Mockups: [Farmhand page](https://claude.ai/artifact/K9JfSHbLPCuiBt3TVjUdpJ#page-farmhand), plus the Greenhouse companion beside Farmhand on the [Greenhouse page](https://claude.ai/artifact/K9JfSHbLPCuiBt3TVjUdpJ#page-greenhouse).

## Screens

| ID | Screen | Area | Mockup | FR |
|---|---|---|---|---|
| F1 | **Chat** | main | FarmhandChat | FR-3–FR-7, FR-12 |
| F2 | **Session list** with profile menu and search | side (replaces file tree) | FarmhandChat, FarmhandProfiles | FR-9–FR-11, FR-20 |
| F3 | **Profile menu** open | popover from the side | FarmhandProfiles | FR-19–FR-22 |
| F4 | **New chat** (empty state) | main | FarmhandProfiles | FR-2 |
| F5 | **Session panel** | right, can be hidden | FarmhandChat | FR-15–FR-18 |
| F6 | **Permission card** in the chat plus Croft's prompt | main | FarmhandChat | FR-6 |
| F7 | **Runs in Tend** with the Terminal companion | main + companion rail | FarmhandRunInTend | FR-23 |
| F8 | **Claude Code missing or too old** | main | — | FR-1 |
| F9 | **Profile not signed in** | main | — | FR-22 |
| F10 | **Profiles settings** | Settings › Farmhand › Profiles | — | FR-19, FR-21 |
| F11 | **Companion mode** beside another sprout, with a chat picker on top | companion area | FarmhandBesideTend (Farmhand page), FarmhandCompanion (Design page) | FR-26 |
| F12 | **Handoff** dialog: files, note, target chat or new (profile, folder), destination | dialog | — | FR-29 |

## States

| Screen | Loading | Empty | Error |
|---|---|---|---|
| F1 Chat | skeleton of the last 3 messages while the session loads | — | process exited: an inline banner with the last stderr lines, **Show output**, **Resume** |
| F2 Session list | skeleton rows | "No chats in this project yet." + **New chat** | store unreadable: "Couldn't read chats for Work." + **Retry** |
| F5 Panel | per section placeholders | Outputs: "No files changed yet." | Connectors: a server failed: its row in red with **Show log** |
| F8 | — | — | "Farmhand needs Claude Code 2.x or newer. Install it, then press Check again." + link to install docs + **Check again** |
| F9 | — | — | "Work isn't signed in. Run `claude` in a terminal with this profile to sign in." + **Copy command** + **Check again** |

## Chat details (F1)

| Element | Behavior |
|---|---|
| User message | right-aligned bubble; attachments as chips |
| Assistant text | Markdown, code blocks with copy and syntax colors; streams in with a caret |
| Tool row | `▸ Name  short-input  summary`; click or `→` expands input and result; long output truncated with **Show all** |
| Edit tool row | `+adds −dels` and **Open diff** (Graft) |
| `tend_run` row | **Open in Tend**; shows running state |
| Plan / tasks | checklist; done items struck through |
| Permission card | tool, command or file, **Allow once** (primary), **Allow for this chat**, **Deny**; `Enter` allows once, `Esc` denies |
| Prompt box | `Enter` sends, `Shift+Enter` new line; `@` file picker; `/` command list; paste image attaches; model and effort menus; Stop replaces Send while running |
| Header | chat title (rename on double-click), state chip (running, waiting for you), `⋯` menu: Rename, Pin, Open in terminal (copies the resume command), Delete from list |

## Keyboard

| Key | Action |
|---|---|
| `⌘N` (in Farmhand) | New chat |
| `⌘.` | Stop |
| `⌥⌘P` | Switch profile… (Croft ADR-50) |
| `⌘L` | Focus the prompt |
| `⌘⇧I` | Show or hide the session panel |
| `⌥⌘I` | Switch between workbench and companion |
| `↑` in an empty prompt | edit the last message |
| `⌘F` | search in this chat |

## App menu (Croft ADR-51)

**Farmhand** menu: New Chat, Resume a Chat…, Stop, ―, Profile ▸ (switcher), Model ▸, Effort ▸, ―, Review Changes in Graft, Open the Chat in a Terminal. View › Session Panel.

## Accessibility

- The message list is a `log` region; new assistant messages are announced politely, streaming isn't announced word by word.
- Tool rows are buttons with `aria-expanded`.
- The permission card takes focus when it appears and returns focus to the prompt after an answer.
