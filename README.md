# Bang On Pro

An open-source, native macOS AI-first video editor for talking-head, YouTube, and podcast shoots — with a Premiere-style timeline, real Effect Controls, and round-trip XML/OTIO export to Premiere Pro and DaVinci Resolve.

Drop in your raw clips, let the editor cut dead air, retakes, and flubs cleanly on measured audio pauses, direct edits in plain English, and fine-tune everything directly on the timeline.

## Highlights

- **Audio-snapped transcript editing:** Local `whisper.cpp` transcription paired with measured audio envelopes so every cut lands cleanly in silence — never clipping syllables.
- **Plain-English AI assistant (`Ask`):** Full parity with every panel and timeline tool — cut/restore lines, switch takes, direct multicam angles, place B-roll across `V2–V5`, animate eased Effect Controls keyframes (zoom-outs, push-ins, pans, fades, crop/flip), drop instant text titles or custom motion graphics, mix music/SFX, grade colour, and switch sequence aspect ratio (`16:9`, `9:16`, `1:1`).
- **Premiere-style timeline & controls:** Selection (`V`), Razor (`C`), `J`/`K`/`L` shuttle, `I`/`O`/`X` marks, `Q`/`W` ripple trims, `⌘K` add edit, `⌘D` dissolve, `⌘C`/`⌘V`, snapping (`S`), zoom-to-fit (`\`), right-click context menus, track mute toggles, `A2` audio waveforms, and `⌘Z`/`⇧⌘Z` persistent undo + project versions.
- **Effect Controls & On-Canvas Transform Box:** Position, Scale, Rotation, Opacity, Crop (Top/Bottom/Left/Right), Flip H/V, and Audio Volume per clip/B-roll, with draggable keyframes, easing curves (`Linear`, `Ease`, `Ease In`, `Ease Out`), and an interactive bounding box over the preview.
- **Instant Titles + Custom Motion Graphics:** Add instant text overlays (`T`) rendered directly by the compositor in zero seconds, or brief full HTML/CSS/SVG/GSAP motion graphics (via HyperFrames) with transparency and explainer speaker-box cards.
- **Multicam, Sound & Finishing:** Audio cross-correlation camera sync (including separate sound recorders), Vision face/lip speaker auto-switching, built-in CC0/synthesized SFX pack + opt-in SFX folders, automatic music ducking, EBU R128 loudness (`-14` / `-16` / `-23` LUFS), colour grading + `.cube` LUTs + camera matching, and proxies for 4K playback.
- **Export anywhere:** HEVC, H.264, ProRes 422, on-demand **Higgsfield Cloud GPU (NVIDIA NVENC)** exporting (`⇧⌘E`, via Higgsfield MCP with auto-stop & hourly credit cap), burned-in subtitles + `.srt`, Final Cut Pro 7 `.xml` (Premiere Pro / Resolve), and `.otio` (OpenTimelineIO).

## Requirements

- **macOS 14.0+** (Apple Silicon recommended) & Xcode Command Line Tools (`swift` 5.9+)
- **FFmpeg:** `brew install ffmpeg`
- **whisper.cpp:** `brew install whisper-cpp` + a GGML Whisper model (e.g. `ggml-small.en.bin`) placed in:
  `~/Library/Application Support/BangOnEditor/models/`
- **AI CLI (choose inside Ask or Settings):**
  - **Antigravity** (`agy`): `curl -fsSL https://antigravity.google/cli/install.sh | bash`
  - **Claude** (`claude`): [Claude Code](https://docs.anthropic.com/en/docs/claude-code) (`claude`, signed in)
  - **ChatGPT** (`codex`): OpenAI Codex CLI (`npm install -g @openai/codex && codex login`)
- **Optional:**
  - Node.js (`brew install node`) for custom AI-designed HyperFrames motion graphics
  - Free [Pexels API key](https://www.pexels.com/api/) (configured in **Settings**) for automatic stock B-roll

## Build & Run

```bash
# Run the test suite
swift test

# Build and package ~/Applications/Bang On Pro.app
bash scripts/make-app.sh

# Launch the app
open "$HOME/Applications/Bang On Pro.app"
```

> **Tip:** If your repo lives on an exFAT external drive, pass `--scratch-path "$HOME/Library/Caches/BangOnEditor/build"` to `swift build` / `swift test` (`scripts/make-app.sh` already does this automatically).

### Command-Line Interface (`boe`)

```bash
swift run boe analyze clip.mp4 --project out/
swift run boe chat out/project.json "do a smooth zoom out at the beginning and add subtitles"
swift run boe assemble out/ cam1.mp4 cam2.mp4
```

## Architecture

| Directory | Purpose |
|---|---|
| `Sources/CutEngine` | Pure editing engine, AVFoundation/CoreImage compositor, Whisper/AI integrations, exporters (shared by app and CLI) |
| `Sources/BangOnEditor` | Native SwiftUI + AppKit desktop editor |
| `Sources/boe` | Command-line tool for scripted analysis, chat edits, and batch exports |
| `Tests/CutEngineTests` | Engine, compositor, and Panel ↔ AI feature-parity tests |
| `Sounds/` | Bundled one-shot SFX pack (synthesized / CC0) |

## License

MIT — see [LICENSE](LICENSE).
