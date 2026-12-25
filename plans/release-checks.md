# Checks to do by hand on the release build

Each needs a real Croft, a real Claude Code or another operating system, which CI does not have.

## Run in Tend
- [ ] With Tend installed, ask a chat to run a long command (for example `flutter run`): it shows in a Tend terminal tab and stops from there (AC-6).
- [ ] Turn "Run builds and tests in Tend" off: a new chat runs commands itself.
- [ ] A file under Outputs opens in Tend with **Open in Tend**, and its diff opens in Graft (AC-5).
