# Changelog

All notable changes to Farmhand. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## Unreleased

### Added
- Handoff between chats: **Hand off…** sends chosen files and a note to a new chat in another open project, under the profile you pick. Croft asks before each file is copied. Needs Croft 0.10.0 or newer. Open Farmhand once in the other project first.
- Ask Farmhand about this: code referred to from Tend is put into the chat's prompt, with its file and lines. It is never sent for you.

## 0.1.1

What the first try on Croft 0.9.0 found. Handoff between chats is still not in: it needs Croft (srctool/croft#342).

### Changed
- Farmhand asks for one more permission, `fs.direct`: its helper reads the open project's folder. Croft shows this at install.

### Fixed
- Farmhand is in Croft's dock and floating menu, with its workbench: the manifest had no `[workbench]`, so Croft kept it on the companion rail only.
- The chat, the chat list and the session panel have styles; the message box is full width.
- The chat's tab names the project, not the project's id.
- Chats in a project start in the project's folder. Croft gives views only an address for it, which was passed to Claude Code as if it were the folder.

## 0.1.0

The first release. Farmhand is a chat with your own Claude Code inside Croft. It needs Claude Code 2.x and Croft with plugin API 0.8.

- Chats that stream, with tool rows, plans, permission cards, `@` files, pasted images, `/` commands and find in chat. Every chat is a normal Claude Code session that resumes in the terminal.
- A list of this project's chats with search, rename, pin and archive; several chats run at once, and a waiting one is marked, badged and notified.
- Profiles for separate Claude Code config folders, added, renamed and removed from Settings › Farmhand › Profiles….
- A session panel: environment, context, connectors and changed files, with diffs in Graft.
- Builds and tests run in Tend when it is installed, and files open there.
- Remote Control per profile and keep-awake, started by a helper at login.
- A companion beside other sprouts with the same chat and draft.

Not in this release:

- The companion needs a Croft with `companions.dock`, which is newer than the 0.8.1 release. Older ones show a message and the chat stays in the workbench.
- Handoff between chats.
- A build for Intel Macs, or for Windows and Linux on Arm.
