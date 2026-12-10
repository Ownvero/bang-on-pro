# Bang On Pro final release report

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
