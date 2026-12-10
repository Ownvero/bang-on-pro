# Bang On Pro

An open-source, native macOS AI-first video editor for talking-head, YouTube, and podcast shoots — with a Premiere-style timeline, real Effect Controls, selectable AI backends (**Antigravity**, **Claude**, **ChatGPT**), experimental, opt-in **Higgsfield Cloud GPU** exporting, and round-trip XML/OTIO export to Premiere Pro and DaVinci Resolve.

Drop in your raw clips, let the editor cut dead air, retakes, and flubs cleanly on measured audio pauses, direct edits in plain English, and fine-tune everything directly on the timeline.

## Highlights

- **Audio-snapped transcript editing:** Local `whisper.cpp` transcription paired with measured audio envelopes so every cut lands cleanly in silence — never clipping syllables.
- **Choose your AI (`Ask` & Settings):** Switch between **Antigravity (`agy`)**, **Claude (`claude`)**, **ChatGPT (`codex`)**, or **Auto** right inside the Ask panel or **Settings (`⌘,`)**. Full parity with every panel and timeline tool — cut/restore lines, switch takes, direct multicam angles, place B-roll across `V2–V5`, add/close V1 gaps, animate eased Effect Controls keyframes (zoom-outs, push-ins, pans, fades, crop/flip), drop instant text titles or custom motion graphics, mix music/SFX, grade colour, and switch sequence aspect ratio (`16:9`, `9:16`, `1:1`).
- **Premiere-style timeline & free V1 gaps:** Selection (`V`), Razor (`C`) with live snapped cut guide, in-place left/right clip trimming, free horizontal clip dragging with real V1 gaps (select any gap and press `⌫` to close, or `⇧⌫` to ripple delete), dual-edge magnetic snapping (`S`) with snap guide lines, `J`/`K`/`L` shuttle, `I`/`O`/`X` marks, `Q`/`W` ripple trims, `⌘K` split, `⌘D` dissolve, `⌘C`/`⌘V`, pinch-to-zoom, zoom-to-fit (`\`), pinned non-scrolling track headers with visibility/mute toggles, `A2` audio waveforms, and `⌘Z`/`⇧⌘Z` persistent undo + project versions.
- **Effect Controls & On-Canvas Transform Box:** Position, Scale, Rotation, Opacity, Crop (Top/Bottom/Left/Right), Flip H/V, and Audio Volume on V1 clips, B-roll (`V2–V5`), and motion graphics, with draggable keyframes, easing curves (`Linear`, `Ease`, `Ease In`, `Ease Out`), and an interactive bounding box with center snap guides directly over the preview.
- **Unified Graphics & Instant Titles:** Add instant text overlays (`T`) rendered in zero seconds, or brief full HTML/CSS/SVG/GSAP motion graphics (via HyperFrames) with transparency and explainer speaker-box cards — all editable right in Effect Controls, the on-canvas Transform Box, and live preview with automatic re-rendering.
- **Multicam, Sound & Finishing:** Audio cross-correlation camera sync (including separate sound recorders), Vision face/lip speaker auto-switching, built-in CC0/synthesized SFX pack + opt-in SFX folders, automatic music ducking, EBU R128 loudness (`-14` / `-16` / `-23` LUFS), colour grading + `.cube` LUTs + camera matching, and 540p background proxies for smooth 4K playback.
- **Export locally or on a Higgsfield Cloud GPU:** Local hardware-accelerated HEVC, H.264, and ProRes 422, on-demand **Higgsfield Cloud GPU (NVIDIA NVENC)** exporting (`⇧⌘E`), burned-in subtitles + `.srt`, Final Cut Pro 7 `.xml` (Premiere Pro / Resolve), and `.otio` (OpenTimelineIO).

## Requirements

- **macOS 14.0+** (Apple Silicon recommended) & Xcode Command Line Tools (`swift` 5.9+)
- **FFmpeg:** `brew install ffmpeg`
- **whisper.cpp:** `brew install whisper-cpp` + a GGML Whisper model (e.g. `ggml-small.en.bin`) placed in:
  `~/Library/Application Support/BangOnEditor/models/`
- **At least one AI CLI (choose inside Ask or Settings):**
  - **Antigravity (`agy`):** `curl -fsSL https://antigravity.google/cli/install.sh | bash`
  - **Claude (`claude`):** [Claude Code](https://docs.anthropic.com/en/docs/claude-code) (`npm install -g @anthropic-ai/claude-code && claude login`)
  - **ChatGPT (`codex`):** OpenAI Codex CLI (`npm install -g @openai/codex && codex login`)
- **Optional:**
  - **Higgsfield Cloud GPU Exporting (experimental, opt-in):** Connect the official Higgsfield MCP (`https://mcp.higgsfield.ai/mcp`) via OAuth in Claude Code — no API key needed (optional prepaid API key from [open.higgsfield.ai](https://open.higgsfield.ai) is also supported in **Settings**)
  - **Node.js (`brew install node`):** For custom AI-designed HyperFrames motion graphics
  - **Free [Pexels API key](https://www.pexels.com/api/):** Configured in **Settings** for automatic stock B-roll

## Higgsfield Cloud GPU Exporting (Experimental)

> **Experimental and off by default.** Cloud GPU export rents paid hardware and spends Higgsfield credits. Turn it on in **Settings → Cloud GPU (Higgsfield) — Experimental**. It runs only through **Claude Code** with a fixed per-tool allowlist; Antigravity and Codex can't drive paid GPU actions in this release.

Bang On Pro can offload exports to an on-demand **Higgsfield NVIDIA GPU** (`L40S`, `H100`, `B200`, `B300`, etc.) using NVIDIA **NVENC** (`hevc_nvenc` / `h264_nvenc`):

1. Connect the Higgsfield MCP server (`https://mcp.higgsfield.ai/mcp`) in **Claude Code**, then enable the experimental toggle in Settings.
2. Open a project in Bang On Pro and press **`⇧⌘E`** (or **Export › Export on Higgsfield GPU…**).
3. Click **Load Live GPUs** (free, read-only) to inspect live GPU tiers and credit pricing, set your **Max Credits / Hour Cap**, and click **Rent GPU & Export…**.
4. Bang On Pro generates a self-contained NVENC FFmpeg render bundle, caches source media in `/workspace` (skipping already-uploaded clips on re-exports), renders on the GPU, downloads the finished file, and **auto-stops the GPU immediately** to halt billing. A red **`GPU Live · Stop`** kill switch stays visible in the top toolbar whenever a GPU box is active.

## Security & Known Limitations

- AI CLIs never run with permission-bypass flags. **Antigravity is text-only** in this release: steps that need file or tool access (workspace reads, motion-graphics design) use Claude or ChatGPT.
- Pexels and Higgsfield keys are stored in `~/Library/Application Support/BangOnEditor/` with owner-only permissions, not yet in the macOS Keychain.
- Report security issues privately: see [SECURITY.md](SECURITY.md).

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

> **Tip:** If your repo lives on an exFAT external drive, pass `--scratch-path "$HOME/Library/Caches/BangOnEditor/build"` to `swift build` / `swift test` (`scripts/make-app.sh` already does this automatically).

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
| `Sounds/` | Bundled one-shot SFX pack (synthesized / CC0) |

## License

MIT — see [LICENSE](LICENSE).
