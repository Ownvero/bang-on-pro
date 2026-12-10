# Bang On Pro final release report

## 1.0.0 source release approval — 10 December 2026

**GO for the 1.0.0 source release.** The exact versioned product snapshot tested on Apple M4, macOS 27.2.1, is `d473fa307e9f33746b1c6977f985ab8171813d57`. This evidence update changes documentation only. The [GitHub release](https://github.com/Ownvero/bang-on-pro/releases/tag/v1.0.0) carries the versioned source archives and the SHA-256 manifest. The approved candidate is integrated into `main`.

GitHub published the annotated `v1.0.0` tag at `8ae740d022d2241e1f6f896f91fcaadf20ef08b4` as the latest stable source release. The public ZIP and tarball were downloaded and both matched the published SHA-256 manifest. This receipt records the immutable release assets without changing the tag. [Verified SHA-256 manifest](v1.0.0.SHA256SUMS)

The versioned checkout passed `swift package resolve`, `swift build -c release`, `bash scripts/make-app.sh` and all 119 XCTest cases with no skips. The suite used the NextDraft interchange fixture, transparent ProRes sample and a synthetic 4096-pixel proxy fixture. The native proxy benchmark measured 99 ms per frame for the original and 50 ms for the proxy. The 1.0.0 bundle passed local signature and metadata verification and opened the fixture in the native editor. The prior product verification below covers real Codex motion graphics, WebKit preview, H.264, HEVC and ProRes movie export, Premiere XML and OTIO generation, and unchanged original footage. The product code is unchanged from that verified snapshot. The tracked-source secret scan passed.

Claude Code authenticated and reached Anthropic through the native graphics workflow. The account's weekly usage allowance had been reached, preventing a completed live Claude render. The failed attempt preserved the existing project graphic. The owner authorised source publication with the live Claude result pending and excluded Premiere host import from this pass. Resolve was unavailable locally. No Developer ID identity was available for this run. This is a source distribution.

## Interactive macOS verification follow-up — 10 December 2026

**NO-GO for `v1.0.0`.** The internal release candidate remains `0.1.0`. The exact tested product commit is `c86bdfdf14a004b784b59f8672837dfe5a1ba81b` on `release-candidate`, tree `add608f88399e464f797c8966a810c8e81c3b356`. The internal source archive has SHA-256 `877f30eb757eb9510e84f13facc8a718dfc7509fc1811d371339eea99b2bba6e`. Remote `main` remains `baaf2a7df64d6248adcfc9528bcc5671302012aa`. There is no public release or tag.

Test environment was an Apple M4 running arm64 macOS 27.2.1 (26B131), Xcode 27.2 (27B52), Swift 6.4.2, standalone CLT package 26.3, Node.js 24.21.0, npm 11.19.0, FFmpeg and FFprobe 9.0.1, whisper.cpp 1.9.5, Claude Code 2.1.332 and Codex CLI 0.172.0. Verification used a separate source checkout, application bundles, profiles and synthetic media. No GitHub Actions, live Higgsfield requests or GPU rentals were used.

| Gate | Observed result |
|---|---|
| Native Swift build and packaging | `swift package resolve`, `swift build -c release` and `bash scripts/make-app.sh <isolated-app>` passed with the default native environment. The binary and plist passed local bundle checks. App ID is `com.bangon.editor`, version and build are `0.1.0`, minimum macOS is 14.0, and SwiftPM tools version is 5.10. The locally built app launched and displayed the imported project. Existing Swift warnings remain. |
| Native automated tests | `swift test --scratch-path <isolated-build>` ran 119 XCTest cases with 118 passed, no failures and one skip. The skip needs the optional 4096-pixel proxy performance fixture. The first alpha test fixture had a translucent background outside the acceptance threshold. A regenerated fixture with fully transparent background and visible foreground passed the existing test without changing its assertions. This run exercised alpha, grading, flicker, transitions, sound selection, project and undo persistence, process timeout and cancellation, export paths and Cloud GPU refusal. |
| Native video and timeline exports | The candidate's CutEngine exported H.264/AAC, HEVC/AAC and ProRes 422/PCM from the multitrack interchange project using AVFoundation. FFprobe identified the requested video and sound codecs, and FFmpeg decoded each complete 2.002-second movie. Premiere XML and the OTIO timeline used for Resolve were generated and parsed. Premiere 2027 launched to an Adobe sign-in prompt in the isolated profile, so host import remains open. Resolve was not installed in Applications. |
| NextDraft interoperability | The existing native `NextdraftInteropTests` passed with a freshly generated NextDraft fixture. Its media, video and audio timing, graphics, transcript and analysis references validated, including the missing-media cases. The GUI opened the multitrack project, played to 00:00:01:25 and displayed its transcript. A separate project sent through NextDraft's native app discovery and export route opened in the QA editor. Frame stepping advanced the playhead, a native split enabled Undo, and undoing enabled Redo. Native movie export and original source checksums passed. The fixture does not qualify as a production multicamera switching and sync retest. |
| HyperFrames | An empty npm cache completed the 0.9.67 scaffold in 5.05 seconds and lint passed. A standalone Chrome-sandbox-requested render produced a decodable 10-second ProRes 4444 MOV. The native app builder verified both pinned digests. Embedded runtime SHA-256 is `86a2ef6f99a452f41a285a4644e91a0aed2ecbd865ad50d0828d958092d1cf53`. |
| AI workers | A genuine Codex design call wrote an HTML graphic. Its original profile blocked FFmpeg dynamic libraries. The tested fix allows read access to known Homebrew package locations in design workers while retaining workspace write scope, network restrictions and the existing approval controls. A second genuine call created an HTML graphic and ran FFmpeg under the sandbox. A full Codex design through GraphicStudio scaffolded, validated, rendered, compressed and saved a 1.3-second lower third. FFprobe and a full decode passed on the render. Claude is installed. An isolated Claude sign-in was unavailable. |
| Security and licences | Gitleaks 8.30.1 reported zero findings on the tracked candidate snapshot. SwiftPM has no external package dependencies. The pinned HyperFrames npm resolution reported zero advisories. MIT, HyperFrames Apache-2.0, Pretext MIT and Unicode notices accompany the package. The 30 excluded WAVs remain absent. The packaged WebKit preview displayed the generated lower third and reloaded an HTML title edit. A benign request to navigate to `about:blank` left the app on its graphic's `bangon:` document. The preview uses a nonpersistent data store. Live Higgsfield rental, upload and remote execution remain disabled. |
| GitHub and signing | GitHub confirmed the repository remains public, private vulnerability reporting is enabled and main blocks force-push and deletion without required status checks. The description and topics were set. No valid Apple Developer ID identity was available. Only the local test bundle was ad-hoc signed. No notarisation, stable tag or asset upload ran. |

Outstanding gates are live Claude design in an authorised QA profile and XML import in a signed-in Premiere instance. The optional proxy benchmark needs an appropriate fixture. Developer ID and notarisation are needed for consumer app binaries. See the [installation, upgrade, uninstall and troubleshooting instructions](../../README.md) and [private security reporting instructions](../../SECURITY.md).


## Native macOS verification — 10 December 2026

**NO-GO for stable and binary release.** The internal candidate remains version `0.1.0`. There is no approved public release and `main` remains at `baaf2a7df64d6248adcfc9528bcc5671302012aa`.

The downloadable GitHub candidate snapshot at `a20ec4f29a0296eece9775e3fd9c5fa5d72d926f` was tested first. An isolated sound-library test fix was subsequently tested and pushed to `release-candidate` as `9c960e24b6512b400e01a2f0033a17b74d8902d8` (verified tree `3c51de3f151d03cfe26ce51c92d4ce8cc98ac18a`). Its local source-only candidate tarball `bang-on-pro-0.1.0-9c960e2-source.tar.gz` has SHA-256 `7107701abf207ce26fb4df2a21fe90c65be6dbc83a6604d624187002f7bca149`. It was withheld from public distribution.

Both runs used an isolated arm64 workspace on macOS 27.2.1 (26B131), Xcode 27.2 (27B52), Apple Swift 6.4.2, standalone Command Line Tools package 26.3, Node.js 24.21.0, npm 11.19.0, FFmpeg and FFprobe 9.0.1, whisper.cpp 1.9.5 with local GGML models present, Claude Code 2.1.332, and Codex CLI 0.172.0. No verified live provider calls, paid GPU rentals, GitHub Actions, or production project changes occurred. No valid code-signing identity was available.

| Gate | Native result |
|---|---|
| Dependency resolve, production build and packaging | Default SwiftPM manifest execution hit `sandbox-exec: sandbox_apply: Operation not permitted`. With workspace-local module caches and SwiftPM's substrate sandbox disabled for the build process only, resolution passed. The Xcode build backend then failed while generating dSYM under the managed session. `swift build --disable-sandbox --build-system native -c release` passed on the patched tree. `bash scripts/make-app.sh <isolated-app>` passed with the same SwiftPM build options and an offline npm cache. Product AI and graphics sandbox settings were untouched. |
| Bundle and installation | The isolated bundle was assembled with ID `com.bangon.editor`, version and build `0.1.0`, minimum macOS 14.0, notices and the pinned runtime. Strict ad-hoc signature verification passed for local testing. Launch Services returned `kLSNoExecutableErr` despite the executable being present. Direct launch with an isolated profile exited with SIGABRT. No interactive GUI evidence was collected. |
| Full native test suite | `swift test --disable-sandbox` with the NextDraft and synthetic ProRes fixtures discovered 119 cases on the patched tree. 112 passed, five failed with 13 assertion failures, and two were skipped. The failures cover colour looks, grading, flicker, transitions and HEVC alpha. Proxy scrubbing and optional Shotcraft fixture cases were skipped. A standalone Core Image diagnostic also produced zero pixels from a solid red input and Metal exposed no default device in this session. These observations do not establish whether any failures reproduce in a normal interactive session. Existing Swift concurrency and deprecation warnings remain. |
| Sound library fix | The stale test assumed Music was scanned implicitly and tried to write into the real user folder. The corrected test uses temporary fixtures and verifies both refusal to copy from an unregistered folder and correct copy/relink for an explicitly selected folder. It passed. Existing application library behavior was preserved. |
| HyperFrames | Both the npm archive digest and runtime digest for 0.9.67 matched during the standalone runtime check and app packaging. Embedded runtime SHA-256 is `86a2ef6f99a452f41a285a4644e91a0aed2ecbd865ad50d0828d958092d1cf53`. The cached 0.9.67 CLI scaffold and lint passed in a disposable directory with Chrome sandbox requested. A motion render with the pinned CLI first failed on the default render-lock location. Retrying with a private workspace lock directory reached render startup and failed with loopback `listen EPERM`. The app's fresh npx resolution and sandboxed WebKit preview remain unverified. The current scaffold timeout is 300 seconds. The earlier limited-environment 30-second timeout was not reproduced with an already provisioned CLI, so this result does not close the cold-resolution case. |
| Exports and interoperability | NextDraft's fixture passed `NextdraftInteropTests` on both the original and patched candidate. A harness against the original candidate wrote XML and OTIO from that fixture and both outputs parsed. Native AVFoundation H.264, HEVC and ProRes export attempts all failed with AVFoundation -11800 and underlying OSStatus -12903. Interactive application handoff, timeline playback/scrubbing, multicamera switching, audio sync, project reopening and undo persistence remain unverified. Premiere is installed but import was not verified. Resolve was not found in Applications. |
| AI and security | Provider configuration, process-control, export-destination and experimental Cloud GPU tests passed. Live AI editing and graphics generation, live preview and WebKit navigation checks remain open. No live Higgsfield operation was attempted, and the offline Cloud GPU refusal and local preview checks passed. Gitleaks 8.30.1 found no secrets in the initial archive or patched candidate tree. SwiftPM has no external package dependencies. A fresh registry advisory query was unavailable; see the previous HyperFrames audit below. |
| Licensing and provenance | MIT licence, CycloneDX 1.5 SBOM, and HyperFrames Apache-2.0, Pretext MIT and Unicode notices were carried into packaging. No excluded WAV files were included or restored. |

The connected GitHub account permitted the candidate fix and this evidence update. Local Git/CLI could not resolve GitHub. The connector did not expose administration endpoints, and prior HTTP 403 results are recorded below. An Ownvero administrator must enable private vulnerability reporting, protect main from force-pushes and deletion without mandatory unavailable CI and update repository metadata as needed. The candidate was not integrated into main. No stable tag, signing with Developer ID, notarisation or release asset upload was performed. [GitHub releases](https://github.com/Ownvero/bang-on-pro/releases)

Repeat the remaining gates in an interactive isolated Mac profile with AppKit, WebKit, Metal and VideoToolbox available and working provider sandboxes. Confirm the cold HyperFrames workflow, verified playback, all three movie codecs, both native apps' handoff and host-editor import before integrating or tagging. Developer ID signing is only required for consumer binary distribution.

## Release decision

| Item | Result |
|---|---|
| Version | `0.1.0` internal source candidate. No public version or tag assigned. |
| Candidate commit | `d4e6328e5a015b7b86c47cff62d029dc14166cf9` |
| Initial `main` | `4da22cc89691162b58a318cb6e90f9176b8cb8aa` |
| Integrated branch | `release-hardening` at `baaf2a7df64d6248adcfc9528bcc5671302012aa` contained four commits and was fast-forwarded into remote `main`. |
| Candidate branch | `release-candidate` contains the remaining corrections and this report. |
| GitHub release | None. [GitHub releases](https://github.com/Ownvero/bang-on-pro/releases) |
| Gates | NO-GO for an official source or binary release. The changed native security boundaries, graphics, local export, and application packaging still require targeted macOS verification. |

The SHA in this report identifies the candidate source snapshot. This evidence report is a separate commit on the candidate branch.

## Findings and resolutions

| Finding | Resolution and evidence |
|---|---|
| BOP-R01 HyperFrames | Pin preview runtime `0.9.67`, verify both tarball and runtime digests, and copy the single runtime and notices into the bundle. Two empty npm caches produced identical runtime bytes. The app development fallback accepts the approved runtime only. |
| BOP-R02 Sound assets | All 30 WAVs first appeared in `8b743fb`. The files lacked provenance in their metadata and repository records. The candidate omits those WAVs and their installation step. The engine retains existing source references and supports user-selected folders. |
| BOP-R03 Cloud GPU | The experiment defaults off. Opt-in enables a deterministic local NVENC bundle preview. Live rental, upload, and remote execution are disabled because spending, cancellation, timeout, and automatic shutdown could not be verified against the provider. The request guard and preview fixtures passed offline. No GPU rental was initiated. |
| BOP-R04 Export integrity | Local movie export stages and validates output before committing it. Destination checks protect source media and are applied to movie and interchange outputs. Premiere XML round-trip metadata covers escaped relink URLs, NTSC frame counts, and audio-only media. OTIO preserves occupied tracks, overlapping elements, sound beds, timing gaps, and file references. Portable exporter regressions passed. Real AVFoundation movie export and host-editor import remain unverified in this run. |
| BOP-R05 Packaging | Source builder validates platform and metadata, stages the app before replacement, and keeps application ID `com.bangon.editor`, existing icons, and minimum macOS 14. Swift 5.10 reflects source syntax already used by the package. The preflight and packaging inputs passed Linux checks. Bundle compilation, signing, install, and launch still need macOS. |
| AI tool and graphics execution | Removed the automatic Codex approval option. Claude uses restricted tools and required sandbox settings, and Codex uses a workspace-specific profile with networking disabled for shell commands. Workers receive a limited environment. Host-side HyperFrames resolution is isolated from the writable graphics project. Workspace paths and graphic media are checked, Git hooks and local overrides are restricted, and live preview navigation is confined to its graphic. Linux verified configuration and portable file checks. Native WebKit and HyperFrames render behavior still gate publication. |

The historical hardening report is retained. BOP-01 and BOP-04 were addressed by scoped provider execution. BOP-02 and BOP-03 are isolated by disabling live Cloud GPU dispatch and upload. BOP-05 remains owner-only local credential files. BOP-06 and BOP-07 were closed by pinning and asset removal. The native build has yet to recheck the BOP-08 Swift concurrency warnings. [Historical hardening report](../release-hardening/RELEASE_REPORT.md)

## Verification run for this candidate

| Check | Result |
|---|---|
| Swift syntax | Swift 6.0.3 frontend parsed all candidate files under `Sources` and `Tests`. |
| Swift portable provider tests | 5/5 in a Foundation-only XCTest harness compiling the repository's `AIProvider`, process helpers, and `AIProviderTests`. |
| Swift portable export and Cloud GPU tests | 7/7 across `ExportIntegrityTests`, `CloudGPUTests`, and the experimental-gate tests in `ReleaseHardeningTests`. The test harness compiles portable repository model and serializer code. OpenTimelineIO 0.18.1 read the generated seven-track, ten-second fixture. The generated NVENC shell script passed `bash -n` and was never executed. |
| Native build and test suite | Pending. The runner is x86-64 Linux. The full Swift 5.9.2 Linux driver rejected the final Swift tools 5.10 manifest. A native package test attempt before the manifest version was corrected reached compilation and could not import `CoreGraphics`. Xcode, AppKit, WebKit, and AVFoundation were unavailable. |
| HyperFrames runtime packaging | `bash -n` passed for both packaging scripts. Two independent npm caches yielded the same tarball and runtime SHA-256 values. The expected macOS-only install refusal on Linux passed. Plist fields, version mapping, and ICNS format were checked without Apple signing tools. |
| Isolated graphics helpers | Exact HyperFrames `0.9.67` version and isolated lint passed. A blank scaffold passed with the normal Linux CLI environment. Scaffold execution with the app-like limited environment hit the 30-second limit. Git's isolated workflow was tested with a disposable local graphics history. No native graphics render ran. |
| Interoperability | The existing `NextdraftInteropTests` passed 1/1 using the repository's decoder and model in a Foundation-only Linux harness against the final NextDraft `v1.0.0-rc.1` fixture. It exercised linked media, video and audio tracks, timed graphics, transcript cache, absent media, and source preservation. The bundle identifier and application paths match. Native launch, playback, and export still need macOS. |
| Workflow and whitespace | `actionlint`, Bash syntax checks, and `git diff --check` passed. GitHub Actions results were outside this release decision. |

To repeat native verification, use macOS 14 or later with Xcode or Command Line Tools providing Swift 5.10 or later. Run `swift package resolve`, `swift build -c release`, and `swift test`. For the cross-product fixture, generate a project with NextDraft's `BOE_INTEROP_OUT` test, then run `BOE_INTEROP_PROJECT=/absolute/project/directory swift test --filter NextdraftInteropTests`. Build a local app with `bash scripts/make-app.sh`, launch it, and target the changed graphics and export paths using fixture media on that Mac.

## Security and licensing

- Gitleaks 8.30.1 reported zero matches in the candidate source archive and all reachable Git history. The pinned optional HyperFrames CLI's separately resolved npm audit reported zero vulnerabilities. SwiftPM has no external package dependencies. Pexels credentials and existing Higgsfield credentials remain in owner-only local files.
- Existing MIT attribution to Bang On Entertainment was preserved. The CycloneDX 1.5 SBOM passed schema validation. Upstream Apache-2.0, Pretext MIT, and Unicode license notices accompany the pinned runtime. Model files, tooling, external services, and their terms are documented separately. [Licence](../../LICENSE) · [Notices](../../THIRD_PARTY_NOTICES.md) · [SBOM](../../sbom.cdx.json)
- Private vulnerability reporting, branch protection, and repository metadata were attempted. GitHub returned HTTP 403. No required Actions status checks were established. Public visibility and Git history were preserved.

## Owner-confirmed acceptance

The owner confirmed existing automated tests, a clean Mac installation, real multicamera production editing, genuine AI-driven video editing, AI-driven revisions, and core product acceptance. These are owner statements for the earlier code. The portable results above are the independently executed checks. The changes since acceptance need targeted native checks.

## Packaging and owner actions

A local candidate archive was reproduced using `git archive | gzip -n`. SHA-256 for `bang-on-pro-0.1.0-candidate.tar.gz` is `a2d3531b50c0ba33b8c2dc8b7d9bd19f916891142106c512dcff5bfafa90d8d6`. It was withheld from GitHub Releases. The installer-pinned HyperFrames runtime SHA-256 is `86a2ef6f99a452f41a285a4644e91a0aed2ecbd865ad50d0828d958092d1cf53`. There are no publicly distributed release assets.

Complete the targeted Mac build and verification above before integrating the candidate, tagging, or publishing it. Launch and test the sandboxed graphics workflow, project handoff, native movie export, and Premiere and Resolve import with fixture media. A source release can proceed once those gates pass. A general-consumer macOS bundle additionally requires authorised Developer ID signing and Apple notarisation. A repository administrator can enable private vulnerability reporting and branch protection. Leave the experimental cloud feature offline until the provider safeguards can be verified. [Install, upgrade, uninstall, and troubleshooting](../../README.md)

## Files changed

```text
A	.github/ISSUE_TEMPLATE/bug_report.yml
A	.github/ISSUE_TEMPLATE/config.yml
A	.github/ISSUE_TEMPLATE/feature_request.yml
A	.github/workflows/ci.yml
A	CHANGELOG.md
A	CONTRIBUTING.md
M	Package.swift
M	README.md
M	ROADMAP.md
A	Resources/Notices/HyperFrames-Apache-2.0.txt
A	Resources/Notices/Pretext-MIT.txt
A	Resources/Notices/Unicode-License-v3.txt
A	SECURITY.md
D	Sounds/Camera Shutter Dslr.wav
D	Sounds/Camera Shutter Snap.wav
D	Sounds/Click Snap.wav
D	Sounds/Click Soft.wav
D	Sounds/Click Thock.wav
D	Sounds/Click Tink.wav
D	Sounds/Ding Celesta.wav
D	Sounds/Ding Glock.wav
D	Sounds/Ding Marimba.wav
D	Sounds/Glitch Burst.wav
D	Sounds/Glitch Chirp.wav
D	Sounds/Glitch Mid.wav
D	Sounds/Glitch Stutter.wav
D	Sounds/Impact Air.wav
D	Sounds/Impact Kick.wav
D	Sounds/Impact Punch.wav
D	Sounds/Impact Sub.wav
D	Sounds/Pop Blip.wav
D	Sounds/Pop Boop.wav
D	Sounds/Pop Bubble.wav
D	Sounds/Pop Soft.wav
D	Sounds/Pop Step.wav
D	Sounds/Pop Wide.wav
D	Sounds/Reverse Swell Cymbal.wav
D	Sounds/Reverse Swell Short.wav
D	Sounds/Riser Dark.wav
D	Sounds/Riser Snatch.wav
D	Sounds/Whoosh Bright.wav
D	Sounds/Whoosh Crisp.wav
D	Sounds/Whoosh Flick.wav
D	Sounds/Whoosh Tight.wav
D	Sounds/Whoosh Whip.wav
M	Sources/BangOnEditor/App.swift
M	Sources/BangOnEditor/EditorStore.swift
M	Sources/BangOnEditor/LiveGraphics.swift
M	Sources/CutEngine/AIProvider.swift
M	Sources/CutEngine/CloudGPU.swift
M	Sources/CutEngine/Exporter.swift
M	Sources/CutEngine/Graphics.swift
M	Sources/CutEngine/PremiereXML.swift
M	Sources/CutEngine/Shell.swift
M	Sources/CutEngine/Sound.swift
M	Sources/CutEngine/SoundLibrary.swift
M	Sources/boe/Chat.swift
M	Sources/boe/main.swift
A	THIRD_PARTY_NOTICES.md
M	Tests/CutEngineTests/AIProviderTests.swift
A	Tests/CutEngineTests/ExportIntegrityTests.swift
A	Tests/CutEngineTests/NextdraftInteropTests.swift
A	Tests/CutEngineTests/ReleaseHardeningTests.swift
A	VERSION
A	docs/release-hardening/RELEASE_REPORT.md
A	sbom.cdx.json
A	scripts/fetch-hyperframes-runtime.sh
M	scripts/make-app.sh
A	docs/release/FINAL_RELEASE_REPORT.md
```
