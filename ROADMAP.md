# Bang On Pro — Architecture & Roadmap

Bang On Pro is a native macOS video editor with AI-assisted editing, a multitrack timeline, and XML and OTIO timeline interchange.

## Design Principles

- **Cut points come from measured audio, not Whisper timestamps.** Whisper word edges lag 0.2–0.3 s after pauses; word cuts snap into the nearest measured pause (`ProjectEditor.edge`) between the chosen words.
- **Source-based non-destructive editing.** Every cut, restore, split, move, effect, and Effect Controls keyframe is anchored to source moments and re-planned deterministically, so changing pacing preserves manual edits.
- **Validated AI operations with feature parity.** The AI never mutates project files directly — it emits structured operations validated and applied as one undo step by `EditAgent.apply`. `FeatureParityTests` checks UI panels and engine capabilities against `EditAgent` so UI features and AI actions stay in sync.
- **Preview = Export.** Playback and export share `CompositionBuilder` and `GradingCompositor` (CoreImage).

## Implemented Capabilities

- **Transcript & rough cut:** Local `whisper.cpp` transcription, loudness envelope mapping, Natural/Tight/Punchy pacing, AI + rule-based flub and retake detection.
- **Multi-clip & take matching:** Automatic story ordering by timecode/filename, cross-clip line alignment, take selection with editor pins.
- **Multicam:** Sample-accurate audio sync (including audio-only recorders), Apple Vision face/lip speaker activity tracking, Viterbi auto-switching, `1–9` / `0` angle overrides.
- **Timeline & NLE tools:** `V` select, `C` razor, `J`/`K`/`L` shuttle, `I`/`O`/`X` marks, `Q`/`W` ripple trims, `⌘K` split, `⌘D` dissolve, `⌘C`/`⌘V` copy/paste, snapping (`S`), `V1` clip drag-reorder & Premiere-style V1 gaps (`⌫` to close, `⇧⌫` ripple delete), `V2–V5` B-roll tracks, track mute controls, `A2` audio waveforms, right-click clip context menus.
- **Effect Controls:** Position, Scale, Rotation, Opacity, Crop (Top/Bottom/Left/Right), Flip H/V, and per-clip Audio Gain, with draggable keyframes, easing curves, on-canvas preview transform handles, and Premiere Basic Motion XML export.
- **Instant Text & Custom Graphics:** Instant compositor-rendered text overlays (`T`), plus optional AI-designed HTML/CSS/GSAP motion graphics (HyperFrames) with explainer speaker-box cards and `GraphicHold` duration stretching.
- **Finishing & Scale:** Plain subtitles + `.srt` + word spelling fixes, colour grading + `.cube` LUTs + camera matching, sequence aspect ratios (`Source`, `16:9`, `9:16`, `1:1`), user-selected sound folders, speech-ducked music, EBU R128 loudness normalization, 540p background proxies, atomic saves, persistent undo, and version snapshots.

## Planned Next

- **Free-form / gap timeline mode:** Optional non-magnetic V1 editing, unlinked A1/V1, and roll/slip/slide tools for pure B-roll montages.
- **Speed & Retime:** Slow motion, speed ramps, and freeze frames.
- **Real-time GPU Effect Controls scrub:** Live preview transform updates without composition rebuilds while dragging sliders.
- **Direct API provider support:** Optional Anthropic/OpenAI/Gemini API keys alongside local `claude`/`codex` CLIs.
- **Automated Premiere & Resolve round-trip test fixtures.**
- **Cloud GPU rental verification.** Verify confirmation, spending limits, upload restrictions, cancellation, timeout, and shutdown before enabling live export.
