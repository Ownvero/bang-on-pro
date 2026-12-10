# Security policy

## Reporting a vulnerability

Report security issues privately using **Security → Report a vulnerability** when the form is
available. If the form is unavailable, request a private channel from an Ownvero maintainer before
sharing technical details. [Private reporting form](https://github.com/Ownvero/bang-on-pro/security/advisories/new)

Include the version or commit, reproduction steps, and the impact you observed. Keep report
details private while the maintainers investigate.

## Supported versions

Only the latest release on the `main` branch receives security fixes.

## Scope

- The Bang On Pro app and the CutEngine library
- External process invocation (ffmpeg, whisper-cli, HyperFrames, AI CLIs)
- Credential storage (Pexels, Higgsfield) and the experimental Cloud GPU export

## Security model

Editing, transcription, and local export run on your Mac. Optional AI and stock integrations send
the data involved in a request to the chosen provider. Claude tool sessions use restricted
permission settings and an explicit tool list. Codex sessions use workspace-specific filesystem
profiles with shell networking disabled. See the release report for availability of paid Cloud GPU
commands and the README for credential storage details.

## Handling secrets

Never paste API keys, OAuth tokens, app passwords or session tokens into issues, logs or
screenshots. If a secret is exposed, revoke it with the provider and create a new one.
