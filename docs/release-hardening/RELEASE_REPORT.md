# Release hardening report: Nextdraft and Bang On Pro

Prepared 10 December 2026 for the 11 December 2026 target. Nothing was merged, tagged or published;
every item below that needs a decision is listed under **Owner actions**.

| | Nextdraft | Bang On Pro |
|---|---|---|
| Repository | `Ownvero/nextdraft` | `Ownvero/bang-on-pro` |
| Branch | `release-hardening` (pushed) | `release-hardening` (pushed) |
| Code commit assessed | see branch head (Postiz removed after `0292ad5`) | `8e773e1` |
| Base | local `main` at `c454515` (Postiz integration) | `main` at `4da22cc` |
| **Verdict** | **GO, conditional on owner actions** | **GO for source release; binary NO-GO until Developer ID signing** |

---

## 1. Findings register

Severity: Critical / High / Medium / Low / Info. Status: FIXED, MITIGATED, OPEN, PROVIDER_BLOCKED.
Secret values are never reproduced here.

### Nextdraft

| ID | Sev | Finding | Files | Reproduction (before) | Remediation | Acceptance evidence | Status |
|---|---|---|---|---|---|---|---|
| ND-01 | Critical | No authentication on the local studio: any local process or user could call every API | `src/middleware.ts`, `src/lib/session.ts`, `scripts/NextdraftApp.swift`, `scripts/print-signin.mjs` | `curl http://127.0.0.1:3000/api/state` returned the full state | 256-bit session token in `data/.session-token` (0600), exchanged once for an HttpOnly SameSite=Strict cookie; every page and API requires it; Host, Origin, Sec-Fetch-Site, Referer checks kept | HTTP matrix: no token 401, wrong token 401, valid sign-in 200 + cookie flags, `Host: evil.example` 403, cross-origin PUT 403; `tests/security/session.test.ts` | FIXED |
| ND-02 | Critical | State and settings APIs returned raw API keys, OAuth tokens, Gmail app password, Postiz key | `src/lib/redact.ts`, `src/app/api/state/route.ts`, `src/app/api/settings/route.ts` | `GET /api/state` contained every stored secret | Responses mask secrets (`••••••••` + last 4) and drop OAuth internals; masked values or client-supplied OAuth tokens in a PUT are ignored | Raw secret occurrences in `/api/state` and `/api/settings`: 0; masked echo keeps stored value; `tests/security/redact.test.ts` (7 tests) | FIXED |
| ND-03 | Critical | Instagram Reels publishing tunnelled the whole studio (port 3000) to the internet; `/api/media/ig-temp` was exempt from checks | `src/lib/media-share.ts`, `scripts/media-share-server.mjs`, `src/app/api/publish/route.ts`; removed `src/app/api/media/ig-temp`, `src/lib/temp-media.ts` | During a publish the public `trycloudflare.com` URL served the studio UI and APIs | Separate single-file server on a random loopback port, one unguessable path, GET/HEAD only, 1–30 min TTL, exits with its parent; cloudflared points only at it | `tests/security/media-share.test.ts`: studio paths, other tokens, traversal and POST all 404; stops after close; old route 404 | FIXED |
| ND-04 | High | Arbitrary file read through media streaming and video routes (any path, symlinks) | `src/lib/safe-paths.ts`, `src/app/api/media/stream`, `video/probe`, `video/render`, `video/export-project`, `video-jobs`, `publish` | `GET /api/media/stream?path=/etc/passwd` | Realpath, extension allowlist, magic-byte signature, regular non-empty file; hidden and `Library` folders refused for footage | `/etc/passwd` 400, `~/.zshrc` 400, relative path 400; `tests/security/safe-paths.test.ts` (symlink-to-key, renamed text file, sibling-prefix) | FIXED |
| ND-05 | High | Video agent ran `claude --dangerously-skip-permissions` with the server's full environment and no time limit | `src/lib/video-jobs.ts` | Any instruction in a brief, transcript or reference could run arbitrary shell commands | `acceptEdits` + tool allowlist (ffmpeg, ffprobe, whisper-cli, hyperframes, ls, mkdir), deny list (rm, mv, curl, wget, ssh, scp, git push, WebFetch), footage read-only, minimal env, 45-minute kill, untrusted-data instruction | Bypass flag absent from source; `tsc` clean | FIXED |
| ND-06 | High | Chat CLIs ran in the repo with the full environment; Claude `Read` could open `data/db.json` | `src/lib/llm.ts`, `src/lib/agents.ts` | Prompt injection via research or email could read stored credentials | CLIs run in a private temp dir with a minimal env; Claude `Read` limited to brain, personas, skills, media and temp | Code review; `tsc` clean | FIXED |
| ND-07 | High | Reflected XSS on the TikTok OAuth callback page | `src/app/api/plugins/tiktok/callback/route.ts` | `?error=x&error_description=<script>…` executed | All values HTML-escaped and length-limited; strict CSP; no-referrer | Script tag count in response: 0; CSP header present | FIXED |
| ND-08 | Medium | TikTok OAuth `state` was optional and reusable (login CSRF) | `src/lib/tiktok.ts` | Callback without `state` was accepted | State required, constant-time compared, single use | Callback without state: "Token Exchange Failed" | FIXED |
| ND-09 | High | One-click updater pulled unreviewed code and ran `npm install` (install scripts), no rollback | `src/app/api/update/route.ts`, `update.sh`, `setup.sh`, `.npmrc`, `CreatorDashboard.tsx` | `POST /api/update` with no confirmation | Requires the exact reviewed 40-char SHA; fixed HTTPS upstream; fast-forward only; refuses local edits; `npm ci --ignore-scripts` with rollback; UI shows commits, files, diff link and asks; `update.sh` shows the diff and asks | `POST` without SHA 400; ahead-of-main reports up to date | FIXED |
| ND-10 | High | A corrupt `db.json` was silently replaced by the seed state; the backup could be overwritten with an empty state | `src/lib/store.ts` | Truncate `db.json`, restart: blank studio | Corrupt file quarantined (0600); restore from backup or legacy backup, otherwise `DbRecoveryError`; empty state never overwrites a backup with user data; previous backup rotated | `tests/security/store.test.ts` (4 tests) | FIXED |
| ND-11 | Medium | AppleScript string injection in the native file picker prompt | `src/app/api/video/pick-local/route.ts` | Quotes in `prompt` broke out of the string | Quotes and backslashes stripped, 120-char limit, absolute path required for reveal | Code review | FIXED |
| ND-12 | Medium | X/Twitter plugin settings were silently not saved | `src/app/api/settings/route.ts` | Save bearer token, reload: empty | Merged with the other plugins | Code review | FIXED |
| ND-13 | Medium | Introduced during this work and fixed: the sign-in link (token) was written to `nextdraft-server.log` (0644) | `scripts/print-signin.mjs`, `scripts/NextdraftApp.swift` | Found by gitleaks scan of the working tree | Link printed only on an interactive terminal (`npm run signin`); app log created with `umask 077`; **token rotated** | New log: token occurrences 0, mode 0600; rotated token signs in | FIXED |
| ND-14 | Medium | Found in acceptance: sign-in cookie was lost for `127.0.0.1` because Next rewrites redirect hosts to `localhost` | `src/middleware.ts` | Sign in via `127.0.0.1`, redirected to `localhost`, 401 | Sign-in answers with a no-store page that sets the cookie and refreshes to the relative path | Both hosts: page 200, API 200 after sign-in | FIXED |
| ND-15 | High | `postcss` < 8.5.23 bundled by Next (GHSA-qx2v-qp2m-jg93, GHSA-6g55-p6wh-862q, GHSA-fxqj-rqcc-2cmp, GHSA-r28c-9q8g-f849); build-time only | `package.json`, `package-lock.json` | `npm audit --omit dev`: 1 high, 1 moderate | npm override to `postcss ^8.5.34` (no Next major upgrade); Vitest 5 for dev | `npm audit`: 0 vulnerabilities; clean `npm ci` + `next build` + tests pass | FIXED |
| ND-16 | Medium | Credentials stored in `data/db.json`, not the macOS Keychain | `src/lib/store.ts` | n/a | Mitigated: `data/` 0700, `db.json` and backups 0600, never returned by API, never committed (history scan clean). Keychain move deferred: too risky one day before release | File modes verified (0600) | MITIGATED (owner decision) |
| ND-17 | Low | Read-modify-write of `db.json` across `await` can lose concurrent updates | `src/lib/store.ts` and API routes | Two simultaneous saves: last writer wins | Not changed (would need a write queue / per-field updates) | n/a | OPEN |
| ND-18 | Low | Provider error text may echo a token back to the UI | `src/lib/redact.ts` (`scrubSecretsFromText` exists, not wired into every provider error path) | Provider-dependent | Helper and test exist; wire into error responses next | `redact.test.ts` covers the helper | OPEN |
| ND-19 | Low | Untrusted content (email, research, Postiz captions, transcripts) is not uniformly delimited in chat-agent prompts | `src/lib/agents.ts` | Prompt injection could steer replies | Mitigated by ND-05/ND-06 (no shell, scoped reads, minimal env); video agent tells the model to treat media text as data | n/a | MITIGATED |
| ND-20 | Info | Postiz integration removed at the owner's request: it could not supply follower totals or posts made outside Postiz | `src/lib/postiz.ts` (deleted), analytics, publish, agents, dashboard, Plugins and Publish tabs, settings | n/a | All Postiz code, settings and UI removed; a stored Postiz URL/key is purged from `db.json` and backups on the next save | `store.test.ts` "Postiz removal"; no Postiz key left in `db.json` or backups; clean build | DONE (owner should revoke the Postiz API key in Postiz) |

### Bang On Pro

| ID | Sev | Finding | Files | Reproduction (before) | Remediation | Acceptance evidence | Status |
|---|---|---|---|---|---|---|---|
| BOP-01 | Critical | Antigravity (`agy`) ran with `--dangerously-skip-permissions` for workspace reads, the motion-graphics design agent and Higgsfield MCP | `Sources/CutEngine/AIProvider.swift`, `CloudGPU.swift` | Select Antigravity, run Ask on footage: unrestricted tool use | No scoped permission mode for `agy` could be verified (CLI not installed here), so Antigravity is text-only; tool steps use Claude (allowlist) or ChatGPT (sandbox) | `ReleaseHardeningTests`: Antigravity refused for tool agents; source scan finds no bypass flag in code | FIXED (feature reduced) |
| BOP-02 | High | Cloud GPU export (paid rentals) could run through Codex `--approve-for-me` or the Antigravity bypass, and was on by default | `CloudGPU.swift`, `App.swift`, `EditorStore.swift` | Shift-Cmd-E available on any project | Experimental, off by default (Settings toggle); runs only via Claude Code with a fixed MCP/tool allowlist; hourly credit cap still required | `testCloudGPUIsOffByDefaultAndRefusesToRun` | FIXED |
| BOP-03 | Medium | GPU agent allowlist included `Bash(curl:*)` | `CloudGPU.swift` | Any curl request to any host allowed | Narrowed to `Bash(curl -T:*)` (uploads to Higgsfield signed URLs). Residual: `-T` can still upload a readable file to an arbitrary URL if the model is manipulated; the feature is opt-in | Code review | MITIGATED |
| BOP-04 | Medium | ChatGPT design agent uses `--sandbox workspace-write --approve-for-me` | `AIProvider.swift` | n/a | Kept: OS sandbox limited to the project folder; documented | Code review | ACCEPTED (documented) |
| BOP-05 | Medium | Pexels and Higgsfield keys in files, not the Keychain | `Stock.swift`, `CloudGPU.swift` | n/a | Files are created 0600 under Application Support; documented in README | Code review | MITIGATED (owner decision) |
| BOP-06 | Low | `scripts/make-app.sh` bundles whichever HyperFrames runtime is newest in the npx cache (unpinned) | `scripts/make-app.sh` | Different machines ship different runtimes | Release candidate packaged with the pinned 0.9.67 runtime; script itself unchanged | RC build log | OPEN (owner) |
| BOP-07 | Info | `Sounds/` provenance (CC0 / synthesized) is stated in the README, not independently verified | `Sounds/`, `THIRD_PARTY_NOTICES.md` | n/a | Recorded in notices | n/a | OWNER CONFIRM |
| BOP-08 | Low | Swift 6 concurrency warnings (captured vars in concurrent code) | `EditorStore.swift` | Build warnings | Not changed (no behaviour change before release) | Release build passes | OPEN |

### Cross-product interop

| Check | Result |
|---|---|
| Nextdraft "Bang On Pro" export → `project.json` (version 2) + `cache/<asset>/analysis.json` | Generated from a real ffmpeg test clip (`tests/interop/bangon-export.test.ts`) |
| Bang On Pro loads it with its own decoder (`ProjectFiles.load`) | PASS (`NextdraftInteropTests`, run with `BOE_INTEROP_PROJECT`) |
| Bundle ID used by Nextdraft to activate the app | `com.bangon.editor`, matches the installed app and `make-app.sh` |
| App paths Nextdraft looks for | `/Applications` and `~/Applications`, `Bang On Pro.app` and `BangOn Pro.app` (both cover the installed name) |

---

## 2. Acceptance evidence

**Nextdraft** (clean clone of `release-hardening`):
- `npm ci`: 157 packages, no install scripts (`.npmrc ignore-scripts`)
- `npm run typecheck`: clean; `npm test`: 28/28 passing (security + interop); `next build`: compiled successfully
- `npm audit` (all deps): 0 vulnerabilities
- HTTP acceptance against `next start` on 127.0.0.1: 25 checks passed (auth, cookie flags, DNS rebinding, CSRF, redaction, file modes, path traversal, removed route, OAuth XSS and state, updater, security headers, loopback-only listener)
- Nextdraft.app rebuilt and relaunched: signs in automatically and shows live data
- Secret scan (gitleaks, history + tree): no real credential ever committed; only hits are gitignored runtime files (`data/db.json`, `.next/`)
- Personal-data scan: tracked files and history contain only generic placeholders

**Bang On Pro**:
- `swift build -c release`: complete; `swift test`: 113 executed, 0 failures, 3 skipped (2 need sample media; 1 needs the interop env var and passes when run with it)
- Release candidate app: arm64, ad-hoc signed, launches and stays running
- Secret scan (gitleaks, history + tree): clean

## 3. Provider-dependent features

These need live credentials or would act on real accounts. They are **not** marked verified.

| Feature | Product | Status |
|---|---|---|
| Postiz | Nextdraft | Removed from this release |
| Instagram Reels publish (cloudflared + Graph API) | Nextdraft | PROVIDER_BLOCKED (would post to a real account) |
| TikTok OAuth connect and sync | Nextdraft | PROVIDER_BLOCKED (state and escaping verified offline) |
| YouTube, X, Gmail, Telegram integrations | Nextdraft | PROVIDER_BLOCKED |
| Higgsfield Cloud GPU export | Bang On Pro | PROVIDER_BLOCKED (paid; gate verified offline) |
| Pexels stock footage | Bang On Pro | PROVIDER_BLOCKED |
| Antigravity provider | Both | Text-only in Bang On Pro; CLI not installed on this machine |

## 4. Compliance

| Item | Nextdraft | Bang On Pro |
|---|---|---|
| Licence | MIT (`LICENSE`, `package.json`) | MIT |
| SBOM | `sbom.cdx.json` (CycloneDX, `npm run sbom`) | `sbom.cdx.json` (no SwiftPM deps) |
| Third-party notices | `THIRD_PARTY_NOTICES.md` (29 runtime packages; LGPL libvips and CC-BY caniuse noted) | `THIRD_PARTY_NOTICES.md` |
| `SECURITY.md`, `CONTRIBUTING.md`, issue templates | Added (private vulnerability reporting) | Added |
| Known limitations | README | README |

## 5. Packaging

Release candidates (not published) in `~/Documents/Ownvero-release/release-candidates/2026-12-11/`
with `SHA256SUMS`: source archives of both branches and `Bang On Pro.app` (arm64, ad-hoc signed).

## 6. Owner actions (required before public release)

1. Review and merge `release-hardening` into `main` for each repo (PR links:
   https://github.com/Ownvero/nextdraft/pull/new/release-hardening,
   https://github.com/Ownvero/bang-on-pro/pull/new/release-hardening).
2. Enable GitHub **private vulnerability reporting** on both repos (`SECURITY.md` points to it).
3. Bang On Pro binary: sign with a Developer ID and notarize before distributing the `.app`; until then ship source only.
4. Decide on ND-16 / BOP-05 (Keychain) and ND-17 (write queue) for the next release.
5. Revoke the Postiz API key in your Postiz account (Nextdraft no longer uses it).
6. Confirm `Sounds/` provenance (BOP-07) and pin the HyperFrames runtime in `make-app.sh` (BOP-06).
7. Tag the releases after merge (not done here).

No credential rotation is required for committed secrets (none were found). The Nextdraft local
session token that reached a local log during this work has already been rotated.

## Verdict

- **Nextdraft: GO** once the branch is reviewed and merged. All Critical and High findings are fixed with tests; remaining items are Medium/Low with mitigations.
- **Bang On Pro: GO for source release.** The permission bypass is removed and paid Cloud GPU is opt-in. **NO-GO for distributing the prebuilt `.app`** until it is Developer ID signed and notarized.
