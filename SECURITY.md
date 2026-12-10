# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub:
**Security → Report a vulnerability** on https://github.com/Ownvero/bang-on-pro
(private vulnerability reporting). Do not open a public issue for security problems.

Include the version or commit, steps to reproduce, and the impact you observed. We aim to
acknowledge reports within 5 working days and to agree a disclosure date with you.

## Supported versions

Only the latest release on the `main` branch receives security fixes.

## Scope

- The Bang On Pro app and the CutEngine library
- External process invocation (ffmpeg, whisper-cli, HyperFrames, AI CLIs)
- Credential storage (Pexels, Higgsfield) and the experimental Cloud GPU export

## Security model

Bang On Pro runs entirely on your Mac. AI providers are local CLIs you install; tool-using
agents run with explicit per-tool allowlists, never with permission bypass flags. Cloud GPU export
rents paid hardware, is experimental and off by default, and requires an hourly credit cap you approve.

## Handling secrets

Never paste API keys, OAuth tokens, app passwords or session tokens into issues, logs or
screenshots. If a secret is exposed, revoke it with the provider and create a new one.
