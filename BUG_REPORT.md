<!-- Template for a bug report. Copy it, fill every section, delete these comments. Paste real output; no secrets, tokens, Claude Code stream contents or personal paths. -->

# <Title: what is wrong, in one line>

| | |
|---|---|
| Issue | srctool/farmhand#<number> |
| Found by | <person or session, and how: a test, a hand check, CI> |
| Commit | <short sha or release, on which branch> |
| OS | <macOS, Windows or Linux, with the version> |
| Croft / Claude Code | <Croft version and plugin API; `claude --version`> |

## Steps
1. <…>
2. <…>

## Expected
<What should happen, and the requirement or design note that says so.>

## Actual
```
<The real output, error message or screenshot description. Not a summary. Scrub tokens and paths.>
```

## Scope
<Which crate, package or view (sidecar, core, protocol, chat, sessions, session-panel), and what else could be affected. Is it in the protocol or the plugin API?>

## Severity
<blocker: nothing works or data is lost / major: a feature is broken, no workaround / minor: a workaround exists / cosmetic>
