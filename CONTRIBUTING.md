# Contributing to Bang On Pro

Thanks for helping. Bang On Pro is MIT licensed; by contributing you agree your contribution is
released under the same licence.

## Before you start

- Open an issue to discuss larger changes first.
- Security problems: follow [SECURITY.md](SECURITY.md), not a public issue.

## Development

```bash
swift build -c release && swift test
```

Run the applicable checks locally and include results and any environment limitations in the pull request.

## Pull requests

- Keep each pull request focused on one change and describe how you tested it.
- Add or update tests for behaviour changes, especially anything touching files, credentials,
  external processes or network access.
- Never commit secrets, personal data, `data/` contents, media files or build output.
- Do not add permission-bypass flags (for example `--dangerously-skip-permissions`) to AI CLI calls.
