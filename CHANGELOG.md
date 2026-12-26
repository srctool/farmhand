# Changelog

All notable changes to Farmhand. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## Unreleased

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

- The companion needs a Croft newer than plugin API 0.8.1. It stays beside Farmhand unless you keep it open from the rail, and coming back to the workbench is a click on Farmhand in the dock.
- Handoff between chats.
- A build for Intel Macs, or for Windows and Linux on Arm.
