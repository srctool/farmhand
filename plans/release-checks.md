# Checks to do by hand on the release build

Each needs a real Croft, a real Claude Code or another operating system, which CI does not have.

## First run on a real Croft
- [ ] The `.sprout` for this machine installs after the unsigned warning, and Farmhand opens (#71, #72).
- [ ] Installing shows that the helper reads this project's files directly; a new chat's Working folder in the session panel is the project's folder.
- [ ] A chat starts and streams; the same session resumes with `claude --resume <id>` in a terminal (AC-1).
- [ ] A chat started in the terminal appears in the list within 2 seconds (AC-2).
- [ ] **Allow once** on a command runs it once, and the next one asks again (AC-3).
- [ ] Two chats run at once; the waiting one is marked, the dock shows a badge and a notification arrives (AC-7).
- [ ] After a restart of the Mac, the helper starts at login when it is turned on in Croft (#72).
- [ ] Smoke test with the Personal and Work accounts (#73).

- [ ] Farmhand has an icon in the dock and the floating menu; clicking it shows the chat list, the chat and the session panel.
- [ ] The workbench and the companion are styled in light and dark, and the companion is usable at its narrowest width.
- [ ] The chat's tab shows the project's name.

## Run in Tend
- [ ] With Tend installed, ask a chat to run a long command (for example `flutter run`): it shows in a Tend terminal tab and stops from there (AC-6).
- [ ] Turn "Run builds and tests in Tend" off: a new chat runs commands itself.
- [ ] A file under Outputs opens in Tend with **Open in Tend**, and its diff opens in Graft (AC-5).

## Menu and keys
- [ ] ⌘N and the **New chat** button start an empty chat with the profile shown.
- [ ] Farmhand › Resume a Chat… lists this project's chats and opens the one picked.
- [ ] After switching profile, New chat and a click in the list use that profile.

## The two modes
- [ ] **Move to companion** (button or ⌥⌘I) goes back to the sprout you were on before and shows the chat beside it, with the same transcript, draft, scroll position and run state (AC-9). Needs Croft 0.9.0 or newer.
- [ ] After moving, it stays beside whichever sprout you focus next (Tend, say), and a run started before keeps streaming there.
- [ ] **Open workbench** in the companion closes it and focuses Farmhand, which has the companion's draft and chat.
- [ ] The companion's menu at the top lists this project's chats, and **New chat** starts one.
- [ ] Switch to another field while a chat is open in each mode: each field keeps its own chat (AC-8).

## Handoff (needs Croft 0.10.0 or newer)
- [ ] With two projects open and Farmhand opened once in each, **Hand off…** sends a `.bonsai` file and a note from a Personal chat to a Work chat in the other project: Croft asks first and names the destination, and the new chat gets the note (AC-10).
- [ ] **Don't allow** writes nothing and starts no chat.

## Profiles
- [ ] Settings › Farmhand › **Profiles…** (and the same item in the Farmhand menu) adds a Work profile for `~/.claude-work`; the list shows only Work's chats, and a new chat writes into that folder (AC-4).
- [ ] **Sign in again** signs that profile in (FR-22).
- [ ] Rename and remove work; removing leaves the folder and its chats.
- [ ] Turn Remote Control on for a profile, and keep-awake; both are still on after Croft restarts (FR-31, FR-32).
- [ ] Settings › Farmhand lists the integration rows for Graft, Tend and Greenhouse (#24).

## Ask Farmhand (needs a Tend with "Ask Farmhand about this" and Croft 0.10.0 or newer)

- [ ] In Tend, select code and pick Ask Farmhand about this: Farmhand's chat shows beside Tend, with the file, lines and code in the prompt, and nothing sent.
- [ ] Do it again with text already typed: the reference goes after it.
- [ ] Do it with Farmhand not open yet in this run of Croft: the reference still arrives.

