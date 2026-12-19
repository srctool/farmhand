---
tags: [farmhand, roadmap]
status: seedling
---
<!-- Generated from the Farmhand design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 06 - Roadmap

Farmhand is the first sprout to join Croft (**L3**, Croft ADR-49). Until L2 ships it's built against the fake host.

| Milestone | Content | Needs from Croft | Version | Done when |
|---|---|---|---|---|
| **M0 Spikes** | M0-1 Claude desktop lists externally started sessions? M0-2 flags, permission-prompt tool, store layout, minimum version; M0-3 stream-json latency through the host | fake host | — | each spike answered in `07 - Decisions` |
| **M1 Chat** | chat, sessions, resume, permission bridge, profiles, `croft mcp` passed in | L2 plugin API, permission prompt, `croft mcp` | 0.1 (joins **L3**) | AC-1–AC-4 |
| **M2 Panel and integrations** | session panel complete; Outputs → Graft; runs in Tend and mirror; Greenhouse companion beside chats | Graft S1 (L4), Tend terminal (L5), companion rail (ADR-54) | 0.2 | AC-5, AC-6 |
| **M3 Polish** | several running chats with badges; attachments and images; `/` commands and skills list; search in text; app menu and keymap entries | ADR-50, ADR-51 host work | **1.0** | AC-7; Overview Done-when |
| Later | other agent CLIs as adapters; remote sessions on a VPS (Croft R1); Farmhand on a phone (Croft R3) | ADR-58 | 1.x | |

## M0 Spikes

| # | Question | How | Decides |
|---|---|---|---|
| M0-1 | Does the Claude desktop Code tab list a session started by headless `claude`? | start one with the real CLI, open Claude desktop | the "open later in Claude desktop" promise in the docs |
| M0-2 | Exact flags: `stream-json` in and out, `--resume`, `--mcp-config`, `--permission-prompt-tool`, `--append-system-prompt`; the store path encoding; the oldest version with all of them | read Claude Code's docs and `--help`; try each | Architecture, minimum version |
| M0-3 | Latency from `claude` stdout to the view through sidecar and host | measure with the fake host | NFR-1 |

## M1 Chat — work items

| # | Work item | Layer | FR |
|---|---|---|---|
| M1-1 | Find and check `claude`; F8 screen | core, view | FR-1 |
| M1-2 | `stream-json` codec with the fixtures | core | FR-3–FR-5 |
| M1-3 | `fake-claude` binary and recorded fixtures | test | — |
| M1-4 | Session store reader and cache index; `fs.changed` watch | core | FR-9 |
| M1-5 | Chat runner: start, send, resume, stop; one process per active chat | sidecar | FR-2, FR-7, FR-8 |
| M1-6 | Permission bridge through `croft mcp` and Croft's prompt | sidecar, host | FR-6 |
| M1-7 | `croft mcp` added to every session | sidecar | FR-13 |
| M1-8 | Profiles: list, add, switch, status; default per field; F9 | core, view | FR-19–FR-22 |
| M1-9 | Session list view with profile menu and search (titles) | view | FR-9–FR-11 |
| M1-10 | Chat view: messages, tool rows, plans, permission card, prompt box (text, `@`) | view | FR-3–FR-6, FR-12 |
| M1-11 | Rename and pin in Farmhand's settings | sidecar | FR-10 |
| M1-12 | Freeze and restore; `keepAlive` while running | sidecar, view | — |

## M2 and M3 — outline

| # | Work item | FR |
|---|---|---|
| M2-1 | Session panel: Environment, Context, Connectors | FR-15–FR-17 |
| M2-2 | Outputs tracker and Graft diff opening; Review in Graft | FR-18 |
| M2-3 | Run in Tend: system prompt, mirror tab | FR-23 |
| M2-4 | Integration settings rows (Croft ADR-53) | — |
| M2-5 | Window scope and the two modes | FR-25, FR-26 |
| M2-6 | Chat pinning to (profile, folder); per-chat MCP field | FR-27, FR-28 |
| M3-1 | Several running chats; waiting marks; dock badge | FR-14 |
| M3-2 | Attachments and images; `/` list from Claude Code | FR-12 |
| M3-3 | Full-text search | FR-11 |
| M3-4 | Farmhand menu, profile switcher keys | FR-24 |
| M3-5 | Handoff between chats | FR-29 |

## Risks

| Risk | Mitigation |
|---|---|
| Claude Code changes `stream-json` or flags | nightly test against the newest Claude Code; the codec tolerates unknown events |
| Claude desktop doesn't list Farmhand's sessions | document "resume in the terminal" as the promise; keep M0-1's answer in the docs |
| Anthropic's terms for tools that drive Claude Code | read before listing publicly; no credentials handled; "works with Claude Code", no Anthropic branding |
| Permission prompt tool unavailable or different | fallback: start chats with Claude Code's own permission mode chosen in Farmhand's settings, and show its prompts as text |
