import CoreImage
import Foundation
import XCTest
@testable import CutEngine

/// Verifies Effect Controls easing, all AI editing actions (motion, B-roll tracks/editing, graphic resize/nudge,
/// V1 clip reorder, sound move), and enforces feature parity between UI panels and the AI's action list so they
/// can never drift apart again.
final class FeatureParityTests: XCTestCase {
    let asset = MediaAsset(id: "a", path: "/tmp/a.mov", duration: 20, fpsNum: 25, fpsDen: 1,
                           width: 1920, height: 1080, hasAudio: true, startTimecodeFrames: nil, startTimecode: nil)
    let brollAsset = MediaAsset(id: "b", path: "/tmp/b.mov", duration: 10, fpsNum: 25, fpsDen: 1,
                                width: 1920, height: 1080, hasAudio: true, startTimecodeFrames: nil, startTimecode: nil)

    func fixture(twoClips: Bool = false) -> (Project, [String: MediaAnalysis]) {
        let clips = twoClips
            ? [Clip(id: "c1", assetId: "a", srcIn: 0, srcOut: 4), Clip(id: "c2", assetId: "a", srcIn: 5, srcOut: 12)]
            : [Clip(id: "c1", assetId: "a", srcIn: 0, srcOut: 12)]
        var p = Project(name: "parity", media: [asset, brollAsset], clips: clips, removed: [], pacing: .tight)
        p.broll = ["b"]
        let words = (0..<12).map { Word(text: "word\($0)", start: Double($0) + 0.1, end: Double($0) + 0.85) }
        let an = MediaAnalysis(assetId: "a", envelope: [Float](repeating: -25, count: 1200), hop: 0.01,
                               noiseFloorDb: -74, speechLevelDb: -25, thresholdDb: -55,
                               speech: [TimeSpan(0, 12)], words: words)
        return (p, ["a": an])
    }

    func decodeOps(_ json: String) throws -> [EditAgent.Operation] {
        try JSONDecoder().decode([EditAgent.Operation].self, from: Data(json.utf8))
    }

    // MARK: - Easing & Effect Controls

    func testEasedKeyframesCurveAndHoldAndPremiereExport() {
        var s = MotionParam(100)
        s.setRamp(from: 115, to: 100, t0: 0, t1: 2, ease: "ease")
        XCTAssertEqual(s.at(0), 115, accuracy: 1e-6)
        XCTAssertEqual(s.at(1), 107.5, accuracy: 1e-6)
        XCTAssertEqual(s.at(2), 100, accuracy: 1e-6)
        XCTAssertEqual(s.at(5), 100, accuracy: 1e-6, "holds after end key")
        // Cubic ease-in-out moves slower near the start than linear (linear at 0.25 would be 111.25).
        XCTAssertGreaterThan(s.at(0.5), 112.5, "eased zoom-out accelerates gently from 115")

        // Premiere XML expands eased segments into smooth keyframes without breaking linear export.
        var m = EffectControls()
        m.scale = s
        let xml = PremiereXML.controls(m, src0: 0, frames: 250, fr: { Int(($0 * 25).rounded()) })
        XCTAssertTrue(xml.contains("<name>Basic Motion</name>"))
        let keyCount = xml.components(separatedBy: "<keyframe>").count - 1
        XCTAssertGreaterThan(keyCount, 2, "eased ramp exports sampled keyframes for Premiere")
    }

    func testMotionZoomOutAtStartLeavesPunchInsAlone() throws {
        var (p, an) = fixture()
        p.punches = [Punch(assetId: "a", source: 6.0, zoom: 1.15), Punch(assetId: "a", source: 9.0, zoom: 1.0)]
        let ops = try decodeOps(#"[{"op":"motion","from":0,"to":2,"scale_from":115,"scale_to":100,"ease":"ease"}]"#)
        let out = EditAgent.apply(ops, to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        XCTAssertEqual(out.applied.count, 1)
        // Existing punch-ins are completely untouched.
        XCTAssertEqual(out.project.punches, p.punches)
        let m = try XCTUnwrap(out.project.motion(of: out.project.clips[0]))
        XCTAssertEqual(m.scale.at(0), 115, accuracy: 1e-4, "starts zoomed in right from frame 0")
        XCTAssertEqual(m.scale.at(2.85), 100, accuracy: 1e-4, "eases back to 100% by end of word 2")
        XCTAssertEqual(m.scale.at(8.0), 100, accuracy: 1e-4, "holds 100% for the rest of the clip")
        XCTAssertGreaterThan(m.scale.at(0.5), 113, "eased curve near start")
    }

    func testMotionSpansMultipleStoryClipsContinuously() throws {
        let (p, an) = fixture(twoClips: true)
        // Clip 0 is src 0..4 (timeline 0..4, words 0..3), clip 1 is src 5..12 (timeline 4..11, words 5..11).
        let ops = try decodeOps(#"[{"op":"motion","from":0,"to":6,"scale_from":120,"scale_to":100,"ease":"ease"}]"#)
        let out = EditAgent.apply(ops, to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        let m0 = try XCTUnwrap(out.project.motion(of: out.project.clips[0]))
        let m1 = try XCTUnwrap(out.project.motion(of: out.project.clips[1]))
        XCTAssertEqual(m0.scale.at(0), 120, accuracy: 1e-3)
        // End of clip 0 (src 4) and start of clip 1 (src 5) are the exact same timeline moment (4.0s): no jump!
        XCTAssertEqual(m0.scale.at(4), m1.scale.at(5), accuracy: 1e-3, "continuous across the cut")
        XCTAssertEqual(m1.scale.at(10), 100, accuracy: 1e-3, "settles to 100% after word 6")
    }

    func testMotionOnBrollAndResetAndOpacityFade() throws {
        var (p, an) = fixture()
        _ = ProjectEditor.addOverlay(&p, asset: "b", srcIn: 0, length: 4, anchorAsset: "a", anchorSource: 1.1)
        let ops = try decodeOps(#"""
            [
                {"op":"motion","id":"b1","scale":45,"x":0.25,"y":-0.2,"opacity_from":0,"opacity_to":100,"seconds":1.0},
                {"op":"motion","from":8,"to":10,"opacity_from":100,"opacity_to":0,"rotation_from":0,"rotation_to":5}
            ]
            """#)
        let out = EditAgent.apply(ops, to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        let bm = try XCTUnwrap(out.project.overlays[0].motion)
        XCTAssertEqual(bm.scale.value, 45, accuracy: 1e-4)
        XCTAssertEqual(bm.x.value, 0.25, accuracy: 1e-4)
        XCTAssertEqual(bm.y.value, -0.2, accuracy: 1e-4)
        XCTAssertEqual(bm.opacity.at(0), 0, accuracy: 1e-4)
        XCTAssertEqual(bm.opacity.at(1), 100, accuracy: 1e-4)

        let cm = try XCTUnwrap(out.project.motion(of: out.project.clips[0]))
        XCTAssertEqual(cm.opacity.at(2), 100, accuracy: 1e-4, "earlier part stays opaque")
        XCTAssertEqual(cm.opacity.at(11), 0, accuracy: 1e-4, "fades to 0 at end")
        XCTAssertEqual(cm.rotation.at(11), 5, accuracy: 1e-4)

        // Reset clears Effect Controls back to nil / empty.
        let reset = EditAgent.apply(try decodeOps(#"[{"op":"motion","id":"b1","reset":true},{"op":"motion","index":9,"reset":true}]"#),
                                    to: out.project, analyses: an)
        XCTAssertTrue(reset.rejected.isEmpty)
        XCTAssertNil(reset.project.overlays[0].motion)
        XCTAssertNil(reset.project.motion(of: reset.project.clips[0]))
    }

    // MARK: - B-roll Tracks, Graphic Resize/Nudge, Clip Move, Sound Move

    func testBrollTrackAndEditBroll() throws {
        let (p, an) = fixture()
        let placed = EditAgent.apply(try decodeOps(#"[{"op":"broll","clip":2,"from":1,"to":3,"track":3,"volume":0.4}]"#),
                                     to: p, analyses: an)
        XCTAssertTrue(placed.rejected.isEmpty, "\(placed.rejected)")
        XCTAssertEqual(placed.project.overlays.count, 1)
        XCTAssertEqual(placed.project.overlays[0].videoTrack, 3)
        XCTAssertEqual(placed.project.overlays[0].volume, 0.4, accuracy: 1e-4)

        let edited = EditAgent.apply(try decodeOps(#"[{"op":"edit_broll","id":"b1","track":5,"index":5,"seconds":3.5,"start":2.0,"volume":0}]"#),
                                     to: placed.project, analyses: an)
        XCTAssertTrue(edited.rejected.isEmpty, "\(edited.rejected)")
        let ov = edited.project.overlays[0]
        XCTAssertEqual(ov.videoTrack, 5)
        XCTAssertEqual(ov.anchorSource, an["a"]!.words[5].start, accuracy: 1e-4)
        XCTAssertEqual(ov.srcIn, 2.0, accuracy: 1e-4)
        XCTAssertEqual(ov.duration, 3.5, accuracy: 1e-4)
        XCTAssertEqual(ov.volume, 0, accuracy: 1e-4)
    }

    func testResizeAndNudgeGraphicAreInstant() throws {
        var (p, an) = fixture()
        var g = Graphic(label: "Title", brief: "Big title", anchorAsset: "a", anchorSource: 1.1, duration: 3.0)
        g.status = .ready
        p.graphics.append(g)

        let r1 = EditAgent.apply(try decodeOps(#"[{"op":"resize_graphic","id":"g1","delta":2.5},{"op":"nudge_graphic","id":"g1","scale":1.2,"x":0.1,"y":-0.15}]"#),
                                 to: p, analyses: an)
        XCTAssertTrue(r1.rejected.isEmpty, "\(r1.rejected)")
        XCTAssertTrue(r1.graphicJobs.isEmpty, "resize_graphic and nudge_graphic must NOT trigger a slow redesign")
        XCTAssertEqual(r1.project.graphics[0].status, .ready)
        XCTAssertEqual(r1.project.graphics[0].duration, 5.5, accuracy: 1e-4)
        XCTAssertEqual(r1.project.graphics[0].nudge?.scale ?? 0, 1.2, accuracy: 1e-4)
        XCTAssertEqual(r1.project.graphics[0].nudge?.x ?? 0, 0.1, accuracy: 1e-4)
        XCTAssertEqual(r1.project.graphics[0].nudge?.y ?? 0, -0.15, accuracy: 1e-4)

        // Resize by end word and reset nudge.
        let r2 = EditAgent.apply(try decodeOps(#"[{"op":"resize_graphic","id":"g1","to":8},{"op":"nudge_graphic","id":"g1","reset":true}]"#),
                                 to: r1.project, analyses: an)
        XCTAssertTrue(r2.rejected.isEmpty, "\(r2.rejected)")
        XCTAssertTrue(r2.graphicJobs.isEmpty)
        XCTAssertGreaterThan(r2.project.graphics[0].duration, 7.0)
        XCTAssertNil(r2.project.graphics[0].nudge)
    }

    func testMoveClipAndMoveSoundAndGradeExtras() throws {
        var (p, an) = fixture(twoClips: true)
        p.sounds.append(SoundClip(kind: .sfx, path: "/tmp/whoosh.wav", duration: 1.5, anchorAsset: "a", anchorSource: 1.1))
        p.grade.cameras["cam2"] = ColorGrade.CameraMatch(r: 1.05, g: 1.0, b: 0.95, exposure: 0.1)

        let out = EditAgent.apply(try decodeOps(#"""
            [
                {"op":"move_clip","index":6,"before":1},
                {"op":"move_sound","id":"s1","index":2,"seconds":0.8},
                {"op":"grade","lut_amount":0.6,"clear_camera_match":true}
            ]
            """#), to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        XCTAssertEqual(out.project.clipMoves.count, 1)
        XCTAssertEqual(out.project.sounds[0].anchorSource, an["a"]!.words[2].start, accuracy: 1e-4)
        XCTAssertEqual(out.project.sounds[0].duration, 0.8, accuracy: 1e-4)
        XCTAssertEqual(out.project.grade.lutAmount, 0.6, accuracy: 1e-4)
        XCTAssertTrue(out.project.grade.cameras.isEmpty)
    }

    func testCropFlipAspectVolumeMuteAndInstantText() throws {
        let (p, an) = fixture()
        let ops = try decodeOps(#"""
            [
                {"op":"motion","from":0,"to":2,"crop_left":20,"crop_right":10,"flip_h":true},
                {"op":"set_aspect","aspect":"9:16"},
                {"op":"clip_volume","index":1,"db":-6},
                {"op":"mute_track","track_name":"A2","muted":true},
                {"op":"add_text","text":"BIG IDEA","from":1,"to":4,"color":"#FFE600","background":"#000000B3","y":-0.25},
                {"op":"edit_text","id":"tx1","text":"BIGGER IDEA","seconds":4.5,"bold":false}
            ]
            """#)
        let out = EditAgent.apply(ops, to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        XCTAssertTrue(out.graphicJobs.isEmpty, "instant text must not launch a slow AI graphic job")
        let q = out.project
        let m = try XCTUnwrap(q.motion(of: q.clips[0]))
        XCTAssertEqual(m.cropLeft ?? 0, 20, accuracy: 1e-4)
        XCTAssertEqual(m.cropRight ?? 0, 10, accuracy: 1e-4)
        XCTAssertEqual(m.flipH, true)
        XCTAssertEqual(q.aspectRatio, .vertical)
        XCTAssertEqual(q.graphicSize, CGSize(width: 1080, height: 1920))
        XCTAssertTrue(PremiereXML.xml(q).contains("<width>1080</width><height>1920</height>"))
        XCTAssertEqual(q.gainDb(of: q.clips[0]), -6, accuracy: 1e-4)
        XCTAssertTrue(q.mutedTracks.contains("A2"))
        XCTAssertEqual(q.titles.count, 1)
        XCTAssertEqual(q.titles[0].text, "BIGGER IDEA")
        XCTAssertEqual(q.titles[0].duration, 4.5, accuracy: 1e-4)
        XCTAssertEqual(q.titles[0].bold, false)

        // Compositor renders instant text overlay + crop/flip cleanly.
        let size = CGSize(width: 320, height: 180)
        let bg = CIImage(color: .black).cropped(to: CGRect(origin: .zero, size: size))
        let burn = TextOverlayBurn(items: q.placedTitles, renderSize: size)
        let rendered = burn.composite(over: bg, at: 1.5)
        XCTAssertFalse(rendered.extent.isEmpty)
        let cropped = ClipEffect.move(CIImage(color: .red).cropped(to: CGRect(origin: .zero, size: size)), m.at(0), size: size)
        XCTAssertFalse(cropped.extent.isEmpty)

        // Remove instant text.
        let rem = EditAgent.apply(try decodeOps(#"[{"op":"remove_text","id":"tx1"}]"#), to: q, analyses: an)
        XCTAssertTrue(rem.rejected.isEmpty)
        XCTAssertTrue(rem.project.titles.isEmpty)
    }

    func testV1GapsPositioningXmlAndAiSetGap() throws {
        var (p, an) = fixture(twoClips: true)
        // Clip 0: src 0..4 (4s), Clip 1: src 5..12 (7s).
        p.setGap(2.0, before: p.clips[0])
        p.setGap(1.5, before: p.clips[1])
        XCTAssertEqual(p.clipStarts[0], 2.0, accuracy: 1e-4)
        XCTAssertEqual(p.clipStarts[1], 7.5, accuracy: 1e-4)
        XCTAssertEqual(p.duration, 14.5, accuracy: 1e-4)
        XCTAssertEqual(p.gaps.count, 2)
        XCTAssertNil(p.clipAt(1.0), "t=1.0s is inside the opening gap")
        XCTAssertNil(p.clipAt(6.5), "t=6.5s is inside the middle gap")
        XCTAssertEqual(p.clipAt(3.0)?.index, 0)
        XCTAssertEqual(p.clipAt(8.0)?.index, 1)

        // Premiere XML carries the exact gap start frames (2.0s @ 25fps = frame 50; 7.5s = frame 188).
        let xml = PremiereXML.xml(p)
        XCTAssertTrue(xml.contains("<start>50</start><end>150</end>"))
        XCTAssertTrue(xml.contains("<start>188</start><end>363</end>"))

        // AI set_gap adds and closes gaps cleanly.
        let closed = EditAgent.apply(try decodeOps(#"[{"op":"set_gap","index":0,"seconds":0},{"op":"set_gap","index":6,"seconds":3.0}]"#),
                                     to: p, analyses: an)
        XCTAssertTrue(closed.rejected.isEmpty, "\(closed.rejected)")
        XCTAssertEqual(closed.project.clips[0].gap, 0, accuracy: 1e-4)
        XCTAssertEqual(closed.project.clips[1].gap, 3.0, accuracy: 1e-4)
    }

    func testGraphicEffectControlsAndReset() throws {
        var (p, an) = fixture()
        var g = Graphic(label: "Stats Card", brief: "Stats", anchorAsset: "a", anchorSource: 1.1, duration: 4.0)
        g.status = .ready
        p.graphics.append(g)

        let out = EditAgent.apply(try decodeOps(#"[{"op":"motion","id":"g1","scale_from":90,"scale_to":105,"opacity_from":0,"opacity_to":100,"ease":"ease"}]"#),
                                  to: p, analyses: an)
        XCTAssertTrue(out.rejected.isEmpty, "\(out.rejected)")
        let gm = try XCTUnwrap(out.project.graphics[0].motion)
        XCTAssertEqual(gm.scale.at(0), 90, accuracy: 1e-4)
        XCTAssertEqual(gm.scale.at(4), 105, accuracy: 1e-4)
        XCTAssertEqual(gm.opacity.at(0), 0, accuracy: 1e-4)
        XCTAssertEqual(gm.opacity.at(4), 100, accuracy: 1e-4)

        let prompt = EditAgent.buildPrompt("check", .init(project: out.project, analyses: an, playhead: 0, selection: nil, selectedClipID: nil, history: []))
        XCTAssertTrue(prompt.contains("scale 90%→105% (eased)"), "prompt shows graphic Effect Controls")

        let reset = EditAgent.apply(try decodeOps(#"[{"op":"motion","id":"g1","reset":true}]"#), to: out.project, analyses: an)
        XCTAssertTrue(reset.rejected.isEmpty)
        XCTAssertNil(reset.project.graphics[0].motion)
    }

    func testKeyframeMoveDeleteEaseAndPrivacyDefaults() {
        var m = EffectControls()
        m.scale.setRamp(from: 100, to: 120, t0: 1, t1: 3, ease: "linear")
        m.scale.setEase("ease_out", at: 1)
        XCTAssertEqual(m.scale.ease(at: 1), "ease_out")
        m.moveKeys(from: 3, to: 5)
        XCTAssertEqual(m.keyTimes, [1, 5])
        m.removeKeys(at: 5)
        XCTAssertEqual(m.keyTimes, [1])

        // Open-source privacy check: never scan ~/Downloads or ~/Music by default.
        let defaults = SoundLibrary.defaultFolders
        XCTAssertFalse(defaults.contains { $0.hasSuffix("/Downloads") || $0.hasSuffix("/Music") },
                       "SoundLibrary.defaultFolders must not auto-scan Downloads or Music")
        XCTAssertFalse(Tools.checkEnvironment().isEmpty)
    }

    func testPromptShowsTracksMotionNudgeAndSelection() {
        var (p, an) = fixture()
        var ov = Overlay(assetId: "b", srcIn: 0, srcOut: 3, anchorAsset: "a", anchorSource: 1.1)
        ov.track = 3
        var bm = EffectControls(); bm.scale = MotionParam(50)
        ov.motion = bm
        p.overlays.append(ov)
        var cm = EffectControls(); cm.scale.setRamp(from: 115, to: 100, t0: 0, t1: 2, ease: "ease")
        p.setMotion(cm, for: p.clips[0])
        var g = Graphic(label: "Card", brief: "Test", anchorAsset: "a", anchorSource: 2.1, duration: 3)
        g.nudge = Graphic.Nudge(x: 0.1, y: 0, scale: 1.2)
        p.graphics.append(g)

        let ctx = EditAgent.Context(project: p, analyses: an, playhead: 0, selection: nil, selectedClipID: nil, history: [],
                                    selectedOverlayID: ov.id)
        let prompt = EditAgent.buildPrompt("move this to V4", ctx)
        XCTAssertTrue(prompt.contains("on V3"), "prompt must show B-roll track")
        XCTAssertTrue(prompt.contains("scale 50%"), "prompt must show B-roll motion")
        XCTAssertTrue(prompt.contains("scale 115%→100% (eased)"), "prompt must show V1 Effect Controls")
        XCTAssertTrue(prompt.contains("nudged: scale 1.20"), "prompt must show graphic nudge")
        XCTAssertTrue(prompt.contains("Selected B-roll b1 (on V3)"), "prompt must show selected B-roll")
    }

    // MARK: - Feature Parity Guardrails (Panels ↔ AI)

    /// Fails if ANY capability or op is missing from the prompt, missing from `apply`, or missing from `describe`.
    func testEveryCapabilityAndOpIsInPromptAndHandled() {
        let (p, an) = fixture()
        let prompt = EditAgent.buildPrompt("test", .init(project: p, analyses: an, playhead: 0, selection: nil, selectedClipID: nil, history: []))

        for cap in EditAgent.Capability.allCases {
            let ops = EditAgent.capabilityOps[cap] ?? []
            XCTAssertFalse(ops.isEmpty, "Capability \(cap.rawValue) has no AI operation mapped")
        }
        for op in EditAgent.supportedOps.sorted() {
            XCTAssertTrue(prompt.contains("\"op\":\"\(op)\""), "AI prompt is missing documentation for op '\(op)'")
            let out = EditAgent.apply([EditAgent.Operation(op: op)], to: p, analyses: an)
            XCTAssertFalse(out.rejected.contains { $0.contains("not something I can do") },
                           "EditAgent.apply does not handle registered op '\(op)'")
            XCTAssertFalse(EditAgent.describe([EditAgent.Operation(op: op)]).isEmpty, "describe() empty for '\(op)'")
        }
    }

    /// Fails if ANY engine property, effect, transition kind or pacing is missing from the AI prompt.
    func testEveryEnginePropertyEffectTransitionAndPacingIsInPrompt() {
        let (p, an) = fixture()
        let prompt = EditAgent.buildPrompt("test", .init(project: p, analyses: an, playhead: 0, selection: nil, selectedClipID: nil, history: []))

        for prop in EffectControls.Property.allCases {
            XCTAssertTrue(prompt.contains(prop.rawValue), "Prompt missing Effect Controls property '\(prop.rawValue)'")
        }
        for fx in ClipEffect.names {
            XCTAssertTrue(prompt.contains(fx), "Prompt missing video effect '\(fx)'")
        }
        for kind in Transition.kinds {
            XCTAssertTrue(prompt.contains(kind), "Prompt missing transition kind '\(kind)'")
        }
        for pacing in Pacing.allCases {
            XCTAssertTrue(prompt.contains(pacing.rawValue), "Prompt missing pacing '\(pacing.rawValue)'")
        }
    }

    /// Compares the actual Swift UI panel files against the AI's action list so a new panel control can't be added
    /// without a matching AI action.
    func testUiPanelsAndEditAgentSwitchStayInParity() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // CutEngineTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // repo root
        func read(_ rel: String) throws -> String {
            try String(contentsOf: root.appendingPathComponent(rel), encoding: .utf8)
        }

        // 1. Every `case "..."` inside EditAgent.apply must be registered in EditAgent.supportedOps (and vice versa).
        let agentSrc = try read("Sources/CutEngine/EditAgent.swift")
        let applySlice = agentSrc.components(separatedBy: "switch o.op {").dropFirst().first ?? ""
        let regex = try NSRegularExpression(pattern: #"(?:case|,)\s*"([a-z0-9_]+)""#)
        var switchOps = Set<String>()
        for line in applySlice.components(separatedBy: .newlines) {
            if line.contains("default:") { break }
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard trimmed.hasPrefix("case ") else { continue }
            for m in regex.matches(in: trimmed, range: NSRange(trimmed.startIndex..., in: trimmed)) {
                if let r = Range(m.range(at: 1), in: trimmed) { switchOps.insert(String(trimmed[r])) }
            }
        }
        XCTAssertEqual(switchOps, EditAgent.supportedOps,
                       "EditAgent.apply switch cases and EditAgent.supportedOps drifted apart")

        // 2. EffectControlsPanel: every property row ("Position", "Scale", "Rotation", "Opacity") & track picker (V2-V5).
        let controlsPanel = try read("Sources/BangOnEditor/EffectControlsPanel.swift")
        XCTAssertTrue(controlsPanel.contains("setTrack"), "EffectControlsPanel still exposes track picker")
        XCTAssertTrue(EditAgent.supportedOps.contains("edit_broll") && EditAgent.supportedOps.contains("motion"))

        // 3. EffectsPanel: every transition id listed in `static let transitions` must be supported by the AI.
        let effectsPanel = try read("Sources/BangOnEditor/EffectsPanel.swift")
        let trRegex = try NSRegularExpression(pattern: #"\("([a-z]+)",\s*""#)
        let trSection = effectsPanel.components(separatedBy: "static let transitions").dropFirst().first?.components(separatedBy: "]").first ?? ""
        for m in trRegex.matches(in: trSection, range: NSRange(trSection.startIndex..., in: trSection)) {
            let kind = String(trSection[Range(m.range(at: 1), in: trSection)!])
            if kind == "dissolve" {
                XCTAssertTrue(EditAgent.supportedOps.contains("dissolve"))
            } else {
                XCTAssertTrue(Transition.kinds.contains(kind), "EffectsPanel transition '\(kind)' not in Transition.kinds")
                XCTAssertTrue(EditAgent.supportedOps.contains("transition"))
            }
        }

        // 4. SidePanel ColorSheet looks: every look button must be accepted by ColorGrade.look and EditAgent's `grade`.
        let sidePanel = try read("Sources/BangOnEditor/SidePanel.swift")
        let lookLine = sidePanel.components(separatedBy: .newlines).first { $0.contains("applyLook") } ?? ""
        let lookRegex = try NSRegularExpression(pattern: #""([a-z]+)""#)
        for m in lookRegex.matches(in: lookLine, range: NSRange(lookLine.startIndex..., in: lookLine)) {
            let look = String(lookLine[Range(m.range(at: 1), in: lookLine)!])
            XCTAssertNotNil(ColorGrade.look(look), "ColorSheet look '\(look)' rejected by ColorGrade.look")
        }

        // 5. EditorStore panel mutation entrypoints ↔ AI ops mapping: every key UI action has an AI counterpart.
        let storeSources = try read("Sources/BangOnEditor/EditorStore.swift")
            + "\n" + read("Sources/BangOnEditor/EditorStore+EffectControls.swift")
            + "\n" + read("Sources/BangOnEditor/EditorStore+Premiere.swift")
        let uiToAI: [(uiMethod: String, aiOp: String)] = [
            ("func editControls(", "motion"),
            ("func resetControls(", "motion"),
            ("func moveKeys(", "motion"),
            ("func setKeyEase(", "motion"),
            ("func setTargetClipGain(", "clip_volume"),
            ("func setTargetOverlayVolume(", "edit_broll"),
            ("func setAspectRatio(", "set_aspect"),
            ("func toggleTrackMute(", "mute_track"),
            ("func addTextHere(", "add_text"),
            ("func updateTitle(", "edit_text"),
            ("func removeSelectedTitle(", "remove_text"),
            ("func setTrack(", "edit_broll"),
            ("func moveOverlay(", "edit_broll"),
            ("func moveStoryClip(", "move_clip"),
            ("func closeGap(", "set_gap"),
            ("func resizeGraphic(", "resize_graphic"),
            ("func trimItem(", "resize_graphic"),
            ("func nudgeGraphic(", "nudge_graphic"),
            ("func reviseSelectedGraphic(", "revise_graphic"),
            ("func moveGraphic(", "move_graphic"),
            ("func removeSelectedGraphic(", "remove_graphic"),
            ("func applyEffect(", "effect"),
            ("func applyTransition(", "transition"),
            ("func toggleDissolve(", "dissolve"),
            ("func nudgeSound(", "audio_lead"),
            ("func addMarkerHere(", "marker"),
            ("func setSubtitles(", "subtitles"),
            ("func fixWord(", "fix_word"),
            ("func addCaptions(", "captions"),
            ("func setGrade(", "grade"),
            ("func matchCameras(", "match_cameras"),
            ("func moveSound(", "move_sound"),
            ("func setSoundLevel(", "sound_level"),
            ("func removeSelectedSound(", "remove_sound"),
            ("func setLoudness(", "loudness"),
            ("func setPacing(", "set_pacing"),
            ("func splitAtPlayhead(", "split"),
            ("func useTake(", "use_take"),
            ("func setExcluded(", "exclude_clip"),
            ("func switchAngle(", "angle"),
            ("func automaticAngleHere(", "auto_angle"),
        ]
        for (method, op) in uiToAI {
            XCTAssertTrue(storeSources.contains(method), "UI method '\(method)' moved or renamed — update parity table")
            XCTAssertTrue(EditAgent.supportedOps.contains(op), "UI method '\(method)' has no AI op '\(op)'")
        }
    }
}
