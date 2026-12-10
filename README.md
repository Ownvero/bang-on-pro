# Bang On Pro

An open-source, native macOS video editor for talking-head, YouTube, and podcast shoots. It includes a multitrack timeline, editable effects, AI-assisted editing with Antigravity, Claude, or ChatGPT, and XML and OpenTimelineIO interchange.

Drop in your raw clips, let the editor cut dead air, retakes, and flubs cleanly on measured audio pauses, direct edits in plain English, and fine-tune everything directly on the timeline.

## Highlights

- **Audio-snapped transcript editing** uses local `whisper.cpp` transcription and measured audio envelopes to find cut points near pauses.
- **Choose your AI** in Ask or Settings (`⌘,`). Ask can cut or restore lines, switch takes and multicam angles, place B-roll, adjust effects, add titles, mix audio, grade colour, and change aspect ratio. Tool and file access varies by provider.
- **Premiere-style timeline & free V1 gaps:** Selection (`V`), Razor (`C`) with live snapped cut guide, in-place left/right clip trimming, free horizontal clip dragging with real V1 gaps (select any gap and press `⌫` to close, or `⇧⌫` to ripple delete), dual-edge magnetic snapping (`S`) with snap guide lines, `J`/`K`/`L` shuttle, `I`/`O`/`X` marks, `Q`/`W` ripple trims, `⌘K` split, `⌘D` dissolve, `⌘C`/`⌘V`, pinch-to-zoom, zoom-to-fit (`\`), pinned non-scrolling track headers with visibility/mute toggles, `A2` audio waveforms, and `⌘Z`/`⇧⌘Z` persistent undo + project versions.
- **Effect Controls & On-Canvas Transform Box:** Position, Scale, Rotation, Opacity, Crop (Top/Bottom/Left/Right), Flip H/V, and Audio Volume on V1 clips, B-roll (`V2–V5`), and motion graphics, with draggable keyframes, easing curves (`Linear`, `Ease`, `Ease In`, `Ease Out`), and an interactive bounding box with center snap guides directly over the preview.
- **Unified Graphics & Instant Titles:** Add instant text overlays (`T`) rendered in zero seconds, or brief full HTML/CSS/SVG/GSAP motion graphics (via HyperFrames) with transparency and explainer speaker-box cards — all editable right in Effect Controls, the on-canvas Transform Box, and live preview with automatic re-rendering.
- **Multicam, sound, and finishing** include audio-based camera sync, Vision speaker detection, user-selected sound folders, music ducking, EBU R128 loudness, `.cube` LUTs, and background proxies.
- **Local export** supports HEVC, H.264, ProRes 422, burned-in subtitles, `.srt`, Final Cut Pro 7 `.xml` for Premiere Pro and DaVinci Resolve, and OpenTimelineIO `.otio`.

## Requirements

- macOS 14 or later and Xcode or Command Line Tools with Swift 5.10 or later. Apple silicon is recommended.
- FFmpeg and FFprobe for media inspection, previews, and export. Install with `brew install ffmpeg`.
- `whisper-cli` and a GGML Whisper model for local transcription. Install with `brew install whisper-cpp`, then put a model such as `ggml-small.en.bin` in `~/Library/Application Support/BangOnEditor/models/`.
- Node.js 22 or later with npm for app packaging and custom HyperFrames motion graphics.
- Install and sign into a supported provider for AI features. Antigravity uses `agy`, Claude uses `claude`, and ChatGPT uses OpenAI Codex CLI (`codex`). Use the provider's official installation instructions and select it in Ask or Settings. Subscription access depends on the provider and plan. API authentication can incur separate usage charges.
- Claude Code 2.1.314 or later is required for workspace tools. Codex must support named filesystem permission profiles and `--ignore-user-config`. Antigravity must support `--sandbox` and review mode in headless runs. Authenticate using each CLI's sign-in flow. Editor-launched workers receive a limited environment.
- Pexels stock search can use a Pexels API key configured in Settings. Pexels and Higgsfield have separate service terms and account requirements.

## Higgsfield Cloud GPU Exporting (Experimental)

Cloud GPU export is experimental and off by default. The experimental interface can prepare a local render plan. Live rentals, uploads, and remote execution are disabled while spending limits and remote cleanup await live verification. Use local movie export. Manage any existing rentals from an older version directly in Higgsfield.

## Security & Known Limitations

- Project files, caches, and local exports stay on your Mac. AI requests can send prompts, transcripts, and selected reference material to the chosen provider. Stock search sends query text to Pexels when enabled.
- AI CLI sign-in is managed by the provider. Pexels and Higgsfield keys are stored in owner-only files under `~/Library/Application Support/BangOnEditor/`. Keep that directory and diagnostic output private.
- Antigravity is text-only. Workflows requiring file or tool access use Claude or ChatGPT.
- XML and OTIO support interchange of timeline edits and media references. Check effects, graphics, and audio in the receiving editor since format support varies.
- The installation omits the prior sound pack because its provenance could not be established. Existing project references and user-selected sound folders still work.
- Report security issues privately through the process in [SECURITY.md](SECURITY.md).

## Build & Run

```bash
git clone https://github.com/Ownvero/bang-on-pro.git
cd bang-on-pro

# Run the test suite
swift test

# Build and package ~/Applications/Bang On Pro.app
bash scripts/make-app.sh

# Launch the app
open "$HOME/Applications/Bang On Pro.app"
```

For a versioned build, use the source archive from the GitHub release or check out its tag before running the script. The script builds a local app and packages the pinned HyperFrames preview runtime. Run it from the source directory that contains `Package.swift`.

### Upgrade and uninstall

Quit Bang On Pro, keep a copy of your project folders and current app if you need to roll back, and run `bash scripts/make-app.sh` from the updated source. The builder replaces the app bundle while keeping project files, media references, and preferences. To uninstall, quit and move `~/Applications/Bang On Pro.app` to the Trash. Keep project folders and `~/Library/Application Support/BangOnEditor/` if you want to retain local settings and models.

### Troubleshooting

- If tools are missing, check **Settings** and confirm `ffmpeg`, `ffprobe`, and `whisper-cli` are installed. Sign into the chosen AI CLI in a terminal and verify it can respond before using Ask.
- If transcription fails, check the model path above. From the command line you can set `BOE_WHISPER_MODEL` to an absolute model path.
- For projects on an external exFAT drive, pass `--scratch-path "$HOME/Library/Caches/BangOnEditor/build"` to `swift build` or `swift test`. For the packaging script, set `BOE_BUILD_DIR` to that path.
- If media was moved, make the source paths available again before rendering. Keep the footage and project directories when moving an edit between systems.

### Command-Line Interface (`boe`)

```bash
swift run boe analyze clip.mp4 --project out/
swift run boe chat out/project.json "do a smooth zoom out at the beginning and add subtitles" --ai antigravity
swift run boe assemble out/ cam1.mp4 cam2.mp4
```

You can override the AI provider for CLI runs with `--ai antigravity|claude|chatgpt|auto` or `BOE_AI_PROVIDER=claude`.

## Architecture

| Directory | Purpose |
|---|---|
| `Sources/CutEngine` | Editing engine, AVFoundation/CoreImage compositor, multi-AI provider layer (`AIProvider`), Higgsfield GPU exporter (`CloudGPU`), Whisper/AI integrations, and XML/OTIO/movie exporters |
| `Sources/BangOnEditor` | Native SwiftUI + AppKit Premiere-style desktop editor |
| `Sources/boe` | Command-line tool for scripted analysis, chat edits, and batch exports |
| `Tests/CutEngineTests` | Engine, compositor, AI provider, Cloud GPU, and Panel ↔ AI feature-parity tests |

## License

MIT — see [LICENSE](LICENSE).
