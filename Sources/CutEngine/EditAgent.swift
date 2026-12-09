import Foundation

/// Plain-English editing. The editor says what they want in their own words; the agent reads the
/// transcript and the current cut, and answers with edit operations the engine checks and applies
/// as one undoable change. Questions get answers, ideas come back as suggestions to apply or not.
public enum EditAgent {
    // MARK: Conversation

    public struct Turn: Codable, Equatable, Identifiable {
        public var id = UUID().uuidString
        public var role: String            // "user" or "editor"
        public var text: String
        public var at = Date()
        /// What was done (editor turns), in words the next request can refer back to.
        public var applied: [String] = []
        /// Operations offered but not applied (suggestions), so they can be applied with one click.
        public var suggested: [Operation] = []
        public var question: String?
        public var options: [String] = []
        public var mode: String?
        public var failed = false
        /// Source time of the first thing this change touched, for "play it".
        public var previewAt: Double?
        public var previewAsset: String?
        /// What the suggestion would do, worked out when it was made (the edit may change after).
        public var suggestedPreview: [String] = []
        public var suggestedDuration: Double?
        public init(role: String, text: String) { self.role = role; self.text = text }

        /// Tolerates fields added later, so an older chat.json still opens.
        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            id = try c.decodeIfPresent(String.self, forKey: .id) ?? UUID().uuidString
            role = try c.decode(String.self, forKey: .role)
            text = try c.decodeIfPresent(String.self, forKey: .text) ?? ""
            at = try c.decodeIfPresent(Date.self, forKey: .at) ?? Date()
            applied = try c.decodeIfPresent([String].self, forKey: .applied) ?? []
            suggested = try c.decodeIfPresent([Operation].self, forKey: .suggested) ?? []
            question = try c.decodeIfPresent(String.self, forKey: .question)
            options = try c.decodeIfPresent([String].self, forKey: .options) ?? []
            mode = try c.decodeIfPresent(String.self, forKey: .mode)
            failed = try c.decodeIfPresent(Bool.self, forKey: .failed) ?? false
            previewAt = try c.decodeIfPresent(Double.self, forKey: .previewAt)
            previewAsset = try c.decodeIfPresent(String.self, forKey: .previewAsset)
            suggestedPreview = try c.decodeIfPresent([String].self, forKey: .suggestedPreview) ?? []
            suggestedDuration = try c.decodeIfPresent(Double.self, forKey: .suggestedDuration)
        }
    }

    public struct Context {
        public var project: Project
        public var analyses: [String: MediaAnalysis]
        public var playhead: Double          // timeline seconds
        public var selection: ClosedRange<Int>?   // story-wide word numbers
        public var selectedClipID: String?
        public var selectedOverlayID: String?
        public var selectedGraphicID: String?
        public var selectedTitleID: String?
        public var selectedSoundID: String?
        public var history: [Turn]
        public init(project: Project, analyses: [String: MediaAnalysis], playhead: Double, selection: ClosedRange<Int>?,
                    selectedClipID: String?, history: [Turn],
                    selectedOverlayID: String? = nil, selectedGraphicID: String? = nil, selectedSoundID: String? = nil,
                    selectedTitleID: String? = nil) {
            self.project = project; self.analyses = analyses; self.playhead = playhead
            self.selection = selection; self.selectedClipID = selectedClipID; self.history = history
            self.selectedOverlayID = selectedOverlayID; self.selectedGraphicID = selectedGraphicID
            self.selectedSoundID = selectedSoundID; self.selectedTitleID = selectedTitleID
        }
    }

    // MARK: Feature parity registry

    /// Every editing capability in Bang On Editor's UI panels and timeline.
    /// Kept in sync with `capabilityOps` and tested in `FeatureParityTests` so UI features and AI actions cannot drift apart.
    public enum Capability: String, CaseIterable {
        case cutWords, restoreWords, restoreCut, pacing, splitClip, moveStoryClip, clipGaps
        case seek, undo
        case takes, excludeClips, storyOrder
        case multicamAngle
        case brollPlace, stockFootage, brollEdit, brollTrack, brollRemove
        case effectControlsMotion, effectControlsOpacity, effectControlsCropFlip, effectControlsReset
        case clipEffect, brollEffect
        case transition, dissolve, audioLead
        case markers
        case graphicCreate, graphicRevise, graphicMove, graphicResize, graphicNudge, graphicRemove
        case instantText
        case houseBrand
        case plainSubtitles, fixSpelling, designedCaptions
        case colorGrade, matchCameras
        case musicAndSfx, soundLevel, soundMove, soundRemove, clipVolume, trackMute, loudness
        case aspectRatio
        case punchIns, matchReference
    }

    /// Maps every app capability to the AI operation(s) that perform it.
    public static let capabilityOps: [Capability: [String]] = [
        .cutWords: ["remove_words"],
        .restoreWords: ["restore_words"],
        .restoreCut: ["restore_cut"],
        .pacing: ["set_pacing"],
        .splitClip: ["split"],
        .moveStoryClip: ["move_clip"],
        .clipGaps: ["set_gap"],
        .seek: ["seek"],
        .undo: ["undo"],
        .takes: ["use_take"],
        .excludeClips: ["exclude_clip", "include_clip"],
        .storyOrder: ["set_order"],
        .multicamAngle: ["angle", "auto_angle"],
        .brollPlace: ["broll"],
        .stockFootage: ["stock"],
        .brollEdit: ["edit_broll"],
        .brollTrack: ["broll", "edit_broll"],
        .brollRemove: ["remove_broll"],
        .effectControlsMotion: ["motion"],
        .effectControlsOpacity: ["motion"],
        .effectControlsCropFlip: ["motion"],
        .effectControlsReset: ["motion"],
        .clipEffect: ["effect"],
        .brollEffect: ["broll", "effect"],
        .transition: ["transition", "remove_transition"],
        .dissolve: ["dissolve"],
        .audioLead: ["audio_lead"],
        .markers: ["marker", "remove_marker"],
        .graphicCreate: ["graphic"],
        .graphicRevise: ["revise_graphic"],
        .graphicMove: ["move_graphic"],
        .graphicResize: ["resize_graphic"],
        .graphicNudge: ["nudge_graphic"],
        .graphicRemove: ["remove_graphic"],
        .instantText: ["add_text", "edit_text", "remove_text"],
        .houseBrand: ["brand"],
        .plainSubtitles: ["subtitles", "remove_subtitles"],
        .fixSpelling: ["fix_word"],
        .designedCaptions: ["captions"],
        .colorGrade: ["grade"],
        .matchCameras: ["match_cameras"],
        .musicAndSfx: ["music", "sfx"],
        .soundLevel: ["sound_level"],
        .soundMove: ["move_sound"],
        .soundRemove: ["remove_sound"],
        .clipVolume: ["clip_volume"],
        .trackMute: ["mute_track"],
        .loudness: ["loudness"],
        .aspectRatio: ["set_aspect"],
        .punchIns: ["punch_ins"],
        .matchReference: ["match_reference"],
    ]

    /// All operation names supported by `apply` and documented in `buildPrompt`.
    public static let supportedOps: Set<String> = Set(capabilityOps.values.flatMap { $0 })

    // MARK: Operations

    public struct Operation: Codable, Equatable {
        public var op: String
        public var from: Int?
        public var to: Int?
        public var id: String?
        public var pacing: String?
        public var index: Int?
        public var note: String?
        public var take: Int?          // use_take: 1-based take number
        public var clip: Int?          // exclude_clip / include_clip: 1-based clip number
        public var order: [Int]?       // set_order: clip numbers in the new order
        public var before: Int?        // move_clip: word index of the clip to place before (nil = end)
        public var angle: Int?         // angle: 1-based angle number of the multicam group
        public var seconds: Double?    // dissolve length, audio_lead (J > 0, L < 0), motion/graphic/broll/sound duration
        public var delta: Double?      // resize_graphic: add/subtract seconds
        public var start: Double?      // broll / edit_broll / motion: offset in seconds inside the clip
        public var track: Int?         // broll / stock / edit_broll: video track 2..5 (V2..V5)
        public var volume: Double?     // broll / edit_broll: audio volume 0..1 (0 = muted)
        // graphic / revise_graphic / move_graphic / resize_graphic / nudge_graphic / brand
        public var brief: String?
        public var label: String?
        public var font: String?
        public var colors: [String]?
        public var style: String?
        // music / sfx / sound_level / move_sound / loudness
        public var db: Double?
        public var duck: Double?
        public var lufs: Double?
        public var zoom: Double?
        // Effect Controls (motion) & nudge_graphic
        public var scale: Double?
        public var scale_from: Double?
        public var scale_to: Double?
        public var x: Double?
        public var x_from: Double?
        public var x_to: Double?
        public var y: Double?
        public var y_from: Double?
        public var y_to: Double?
        public var rotation: Double?
        public var rotation_from: Double?
        public var rotation_to: Double?
        public var opacity: Double?
        public var opacity_from: Double?
        public var opacity_to: Double?
        public var ease: String?       // motion: "ease" (default), "ease_in", "ease_out", "linear"
        public var reset: Bool?        // motion / nudge_graphic: reset back to defaults
        public var crop_top: Double?
        public var crop_bottom: Double?
        public var crop_left: Double?
        public var crop_right: Double?
        public var flip_h: Bool?
        public var flip_v: Bool?
        // aspect ratio / track mute / instant text overlays
        public var aspect: String?
        public var track_name: String?
        public var muted: Bool?
        public var text: String?
        public var color: String?
        public var background: String?
        public var bold: Bool?
        public var fade: Double?
        // subtitles / fix_word / grade
        public var word: String?
        public var fix: String?
        public var size: Double?
        public var caps: Bool?
        public var chars: Int?
        public var look: String?
        public var exposure: Double?
        public var contrast: Double?
        public var saturation: Double?
        public var warmth: Double?
        public var tint: Double?
        public var vignette: Double?
        public var lut: String?
        public var lut_amount: Double?
        public var clear_camera_match: Bool?
        public var kind: String?       // sfx from the library
        public var layout: String?     // graphic: "card" = full-screen explainer card with the speaker in a box on the right
        public var effect: String?     // broll / effect: a look on one shot (bw, flicker, sepia, blur, vignette, warm, cool, punchy, none)
        public var query: String?      // stock: what the footage should show
        public var stock: [String]?    // graphic: stock clips to show inside it, one query each
        public var files: [String]?    // graphic: files to show inside it (filled in from "stock")
        public var asset: String?      // broll: a clip by its id (set when stock footage is downloaded)
        public init(op: String, from: Int? = nil, to: Int? = nil, id: String? = nil, pacing: String? = nil, index: Int? = nil,
                    note: String? = nil, take: Int? = nil, clip: Int? = nil, order: [Int]? = nil, angle: Int? = nil,
                    seconds: Double? = nil, start: Double? = nil, brief: String? = nil, label: String? = nil,
                    db: Double? = nil, duck: Double? = nil, lufs: Double? = nil) {
            self.brief = brief; self.label = label; self.db = db; self.duck = duck; self.lufs = lufs
            self.op = op; self.from = from; self.to = to; self.id = id; self.pacing = pacing; self.index = index; self.note = note
            self.take = take; self.clip = clip; self.order = order; self.angle = angle
            self.seconds = seconds; self.start = start
        }
    }

    public struct Answer {
        public var reply: String
        public var mode: String              // apply | suggest | answer | ask
        public var operations: [Operation]
        public var question: String?
        public var options: [String]
        public var provider: String
        public init(reply: String, mode: String, operations: [Operation], question: String?, options: [String], provider: String) {
            self.reply = reply; self.mode = mode; self.operations = operations; self.question = question
            self.options = options; self.provider = provider
        }
    }

    public struct Outcome {
        public var project: Project
        public var applied: [String]          // one line per change, plain English
        public var rejected: [String]         // operations that were invalid and skipped
        public var seekWord: Int?             // move the playhead here
        public var undo = false               // the editor asked to undo the last change
        public var previewAt: Double?         // source time of the first change
        public var previewAsset: String?      // …in this clip
        public var graphicJobs: [String] = [] // graphics to design or change now (ids); slow, so the caller runs them
        public var matchCameras = false       // measure the cameras and match them (slow, so the caller runs it)
    }

    // MARK: Ask

    public static func ask(_ request: String, context: Context) throws -> Answer {
        let prompt = buildPrompt(request, context)
        var errors: [String] = []
        for provider in ["claude", "codex"] {
            do {
                let raw = try callModel(provider, prompt)
                if let a = parse(raw, provider: provider) { return a }
                errors.append("\(provider): unreadable answer")
            } catch { errors.append("\(provider): \(error.localizedDescription)") }
        }
        throw EngineError.toolFailed("AI", 1, errors.joined(separator: "; "))
    }

    static func callModel(_ provider: String, _ prompt: String) throws -> String {
        if provider == "claude" {
            guard let claude = Tools.find("claude") else { throw EngineError.toolMissing("claude") }
            // A full pass (a reference matched, a dozen graphics briefed) can take several minutes to write.
            let t0 = Date()
            let r = try run(claude, ["-p", "--output-format", "text", "--tools", ""], stdin: prompt, timeout: 600, cwd: NSTemporaryDirectory())
            if r.status != 0, Date().timeIntervalSince(t0) > 595 { throw EngineError.other("claude took longer than 10 minutes") }
            guard r.status == 0 else { throw EngineError.toolFailed("claude", r.status, String((r.stderr + r.stdout).suffix(800))) }
            return r.stdout
        }
        guard let codex = Tools.find("codex") else { throw EngineError.toolMissing("codex") }
        let out = NSTemporaryDirectory() + "boe_codex_\(UUID().uuidString).txt"
        let r = try run(codex, ["exec", "--skip-git-repo-check", "-o", out, prompt], timeout: 240, cwd: NSTemporaryDirectory())
        guard r.status == 0 else { throw EngineError.toolFailed("codex", r.status, r.stderr) }
        defer { try? FileManager.default.removeItem(atPath: out) }
        return (try? String(contentsOfFile: out, encoding: .utf8)) ?? ""
    }

    // MARK: Prompt

    /// Short ids for the removals worth naming (not plain pauses), in source order.
    public static func namedCuts(_ p: Project) -> [(id: String, r: RemovedRange)] {
        p.removed.filter { $0.reason != .silence && $0.reason != .lead }
            .sorted { $0.span.start < $1.span.start }
            .enumerated().map { ("c\($0.offset + 1)", $0.element) }
    }

    public static func buildPrompt(_ request: String, _ c: Context) -> String {
        let p = c.project, an = c.analyses
        let sw = StoryWords(p, an)
        let fps = p.media.first?.fps ?? 0
        let clipNo = Dictionary(uniqueKeysWithValues: p.media.enumerated().map { ($1.id, $0 + 1) })
        // Transcript per clip: index:word (numbers run across all clips), cut words marked with ✂,
        // a new line at each long pause.
        var lines: [String] = []
        for m in p.media {
            if let g = p.group(of: m.id), g.audio != m.id {
                lines.append("— CLIP \(clipNo[m.id]!): \(m.fileName) — camera angle \(g.number(m.id)!) of clip \(clipNo[g.audio] ?? 0)'s multicam (picture only)")
                continue
            }
            guard let a = an[m.id], let base = sw.start[m.id] else {
                lines.append("— CLIP \(clipNo[m.id]!): \(m.fileName) (not analysed yet)"); continue
            }
            let off = p.excluded.contains(m.id) ? " — LEFT OUT of the edit" : ""
            lines.append("— CLIP \(clipNo[m.id]!): \(m.fileName), \(String(format: "%.0fs", m.duration))\(m.startTimecode.map { ", TC " + $0 } ?? "")\(off)")
            var line = ""
            let w = a.words
            for (i, word) in w.enumerated() {
                if i > 0 && word.start - w[i - 1].end >= 0.6 && !line.isEmpty { lines.append(line); line = "" }
                if line.isEmpty { line = String(format: "(%@) ", formatTime(word.start)) }
                let kept = ProjectEditor.isKept(word, asset: m.id, in: p.clips)
                line += "\(base + i):\(kept ? "" : "✂")\(word.text) "
                if line.count > 200 { lines.append(line); line = "" }
            }
            if !line.isEmpty { lines.append(line) }
        }
        if p.media.count > 1 {
            let order = p.storyOrder.compactMap { clipNo[$0.id] }.map(String.init).joined(separator: ", ")
            lines.append("STORY ORDER of the clips: \(order)")
        }

        let cuts = namedCuts(p).map { item -> String in
            let range = an[item.r.assetId].flatMap { ProjectEditor.words(in: item.r.span, $0) }
                .flatMap { r in sw.global(item.r.assetId, r.lowerBound).map { g in "words \(g)–\(g + r.count - 1)" } } ?? "no words"
            return "\(item.id): \(item.r.reason.label), \(range), \(String(format: "%.1fs", item.r.span.duration))\(item.r.note.isEmpty ? "" : " — \(item.r.note)")"
        }
        let takes = p.takeGroups.enumerated().map { gi, g -> String in
            let opts = g.takes.enumerated().map { ti, t -> String in
                let s = sw.global(t.assetId, t.from) ?? -1, e = sw.global(t.assetId, t.to) ?? -1
                return "take \(ti + 1) = clip \(clipNo[t.assetId] ?? 0) words \(s)–\(e)\(ti == g.chosen ? " (IN USE)" : "")"
            }.joined(separator: "; ")
            return "t\(gi + 1): “\(g.text.prefix(60))” — \(opts)"
        }

        // Multicam: the angles, and which one is on screen for each stretch of kept words.
        var multicam: [String] = []
        for g in p.multicam {
            let names = g.angles.enumerated().map { k, a in
                "angle \(k + 1) = clip \(clipNo[a.assetId] ?? 0) \(p.asset(a.assetId)?.fileName ?? "")" + (g.people[a.assetId].map { ", shows \($0) \($0 == 1 ? "person" : "people")" } ?? "")
            }.joined(separator: "; ")
            multicam.append("Clip \(clipNo[g.audio] ?? 0) is a multicam: \(names). Sound from angle \(g.number(g.audio) ?? 1).")
            var runs: [(Int, Int, Int)] = []      // first word, last word, angle
            if let a = an[g.audio], let base = sw.start[g.audio] {
                for (i, w) in a.words.enumerated() {
                    let mid = (w.start + w.end) / 2
                    guard let c = p.clips.first(where: { $0.assetId == g.audio && mid >= $0.srcIn && mid < $0.srcOut }),
                          let n = g.number(c.videoAsset) else { continue }
                    if let last = runs.last, last.2 == n { runs[runs.count - 1].1 = base + i } else { runs.append((base + i, base + i, n)) }
                }
            }
            let yours = g.overrides.count
            multicam.append("On screen now: " + runs.prefix(80).map { "words \($0.0)–\($0.1) angle \($0.2)" }.joined(separator: "; ")
                            + " (automatic: cut to whoever is speaking\(yours > 0 ? "; \(yours) stretches chosen by the editor" : ""))")
        }

        // Timeline: B-roll clips, B-roll laid over the story, cut styles, markers.
        func wordAt(_ asset: String, _ s: Double) -> Int? {
            guard let a = an[asset], let base = sw.start[asset], !a.words.isEmpty else { return nil }
            return base + a.words.indices.min { abs(a.words[$0].start - s) < abs(a.words[$1].start - s) }!
        }
        var timeline: [String] = []
        let brollClips = p.media.filter { p.broll.contains($0.id) }
        if !brollClips.isEmpty {
            timeline.append("B-ROLL CLIPS (pictures to lay over the story, not in it): " + brollClips.map {
                "clip \(clipNo[$0.id]!) = \($0.fileName) (\(String(format: "%.1fs", $0.duration)))" + (p.brollNotes[$0.id].map { ": " + $0 } ?? "") }.joined(separator: "; "))
        }
        for (k, o) in p.overlays.enumerated() {
            let w = wordAt(o.anchorAsset, o.anchorSource).map { "from word \($0)" } ?? "(its moment is cut out, not shown)"
            var extras = ""
            if let fx = o.effect { extras += ", \(fx)" }
            if o.volume > 0.001 { extras += String(format: ", audio %.0f%%", o.volume * 100) }
            if let m = o.motion, !m.isIdentity { extras += ", motion: \(m.summary)" }
            timeline.append(String(format: "b%d: B-roll clip %d on V%d %@, %.1fs long%@", k + 1, clipNo[o.assetId] ?? 0, o.videoTrack, w, o.duration, extras))
        }
        for c in p.clips {
            if let m = p.motion(of: c), !m.isIdentity {
                let r = an[c.assetId].flatMap { ProjectEditor.words(in: TimeSpan(c.srcIn, c.srcOut), $0) }
                let rangeStr = r.flatMap { rr in sw.global(c.assetId, rr.lowerBound).map { "words \($0)–\($0 + rr.count - 1)" } } ?? "clip"
                timeline.append("Effect Controls on V1 (\(rangeStr)): \(m.summary)")
            }
        }
        for (k, x) in p.transitions.enumerated() {
            timeline.append("t\(k + 1): \(x.kind) transition at word \(wordAt(x.assetId, x.source).map(String.init) ?? "(cut out)")")
        }
        for st in p.cutStyles {
            guard let w = wordAt(st.assetId, st.at) else { continue }
            var parts: [String] = []
            if st.dissolve > 0 { parts.append(String(format: "%.1fs dissolve", st.dissolve)) }
            if st.audioLead > 0 { parts.append(String(format: "J-cut, sound %.1fs early", st.audioLead)) }
            if st.audioLead < 0 { parts.append(String(format: "L-cut, sound runs %.1fs on", -st.audioLead)) }
            timeline.append("Cut before word \(w): " + parts.joined(separator: ", "))
        }
        for (k, m) in p.markers.enumerated() {
            timeline.append("m\(k + 1): marker at word \(wordAt(m.assetId, m.source) ?? -1): \(m.note)")
        }
        let placedG = Set(p.placedGraphics.map(\.graphic.id))
        for (k, g) in p.graphics.enumerated() {
            let at = wordAt(g.anchorAsset, g.anchorSource).map { "word \($0)" } ?? "?"
            var line = "g\(k + 1): graphic “\(g.label)” at \(at), \(String(format: "%.1fs", g.duration)), \(g.status.rawValue)"
            if !placedG.contains(g.id) { line += " (its moment is cut, not showing)" }
            if let n = g.nudge, !n.isIdentity {
                line += String(format: " (nudged: scale %.2f, x %+.2f, y %+.2f)", n.scale, n.x, n.y)
            }
            if let gm = g.motion, !gm.isIdentity {
                line += " (motion: \(gm.summary))"
            }
            line += ". Brief: \(g.brief.prefix(300))"
            if !g.revisions.isEmpty { line += " Changes made: " + g.revisions.map { "“\($0.prefix(120))”" }.joined(separator: "; ") }
            if let m = g.message { line += " Designer's note: \(m.prefix(160))" }
            timeline.append(line)
        }
        for (k, tx) in p.titles.enumerated() {
            let at = wordAt(tx.anchorAsset, tx.anchorSource).map { "word \($0)" } ?? "?"
            timeline.append(String(format: "tx%d: text “%@” at %@, %.1fs, size %.1f%%, colour %@", k + 1, tx.text, at, tx.duration, tx.size * 100, tx.color))
        }
        if p.aspectRatio != .source { timeline.append("Sequence aspect ratio: \(p.aspectRatio.label)") }
        if !p.mutedTracks.isEmpty { timeline.append("Muted tracks: \(p.mutedTracks.sorted().joined(separator: ", "))") }
        if !p.brand.isEmpty { timeline.append("House style for graphics: \(p.brand.summary)") }
        if !p.soundFiles.isEmpty {
            timeline.append("SOUND FILES (music / effects to use): " + p.soundFiles.enumerated().map {
                "\($0.offset + 1). \($0.element.name) (\(String(format: "%.1fs", $0.element.duration)))" }.joined(separator: "; "))
        }
        let lib = SoundLibrary.cached()
        if !lib.entries.isEmpty {
            timeline.append("SOUND EFFECTS LIBRARY (real recordings on this Mac; place by kind): " + lib.counts.map { "\($0.0) (\($0.1))" }.joined(separator: ", "))
        }
        let placedS = Dictionary(uniqueKeysWithValues: p.placedSounds.map { ($0.sound.id, $0.start) })
        for (k, s) in p.sounds.enumerated() {
            let at = wordAt(s.anchorAsset, s.anchorSource).map { "word \($0)" } ?? "?"
            timeline.append("s\(k + 1): \(s.kind.rawValue) \(s.name) at \(at)\(placedS[s.id] == nil ? " (its moment is cut)" : ""), \(String(format: "%.1fs, %+.0f dB, dips %.0f dB under speech", s.duration, s.gainDb, s.duckDb))")
        }
        if let r = p.reference {
            timeline.append("REFERENCE VIDEO being matched: \(r.name): \(r.measured). Look: \(r.summary.prefix(400))"
                + (r.captions.isEmpty ? "" : " Captions: \(r.captions.prefix(200))") + (r.music.isEmpty ? "" : " Music: \(r.music.prefix(150))")
                + (r.graphics.isEmpty ? "" : " Graphics: \(r.graphics.prefix(500))"))
            if let moves = r.moves, !moves.isEmpty {
                timeline.append("REFERENCE MOVES, in order (rebuild these on THIS video's own lines when matching it):\n" + moves.enumerated().map { "  R\($0.offset + 1). \($0.element)" }.joined(separator: "\n"))
            }
        }
        if let f = p.feelOverride { timeline.append(String(format: "Pauses matched to the reference: up to %.2fs kept", f.maxPause)) }
        if !p.punches.isEmpty {
            let zs = p.placedPunches.filter { $0.punch.zoom > 1.001 }
            timeline.append("Punch-in zooms: \(zs.count) on the edit" + (zs.first.map { String(format: " (%.0f%%)", ($0.punch.zoom - 1) * 100) } ?? ""))
        }
        timeline.append("Export loudness: " + (p.mix.loudness.map { String(format: "%.0f LUFS", $0) } ?? "off"))

        var here = "Playhead: \(formatTime(c.playhead, fps: fps)) on the edit"
        if let loc = p.locate(c.playhead), let a = an[p.clips[loc.index].assetId] {
            let id = p.clips[loc.index].assetId, w = a.words, src = loc.source
            if let wi = w.indices.min(by: { abs((w[$0].start + w[$0].end) / 2 - src) < abs((w[$1].start + w[$1].end) / 2 - src) }),
               let g = sw.global(id, wi) {
                here += ", on word \(g) “\(w[wi].text)” (clip \(clipNo[id] ?? 0))"
            }
        }
        var sel = "Nothing is selected."
        if let s = c.selection, s.upperBound < sw.entries.count {
            sel = "Selected words \(s.lowerBound)–\(s.upperBound): “\(sw.entries[s].map(\.word.text).joined(separator: " "))”"
        } else if let id = c.selectedOverlayID, let k = p.overlays.firstIndex(where: { $0.id == id }) {
            sel = "Selected B-roll b\(k + 1) (on V\(p.overlays[k].videoTrack))"
        } else if let id = c.selectedGraphicID, let k = p.graphics.firstIndex(where: { $0.id == id }) {
            sel = "Selected graphic g\(k + 1) “\(p.graphics[k].label)”"
        } else if let id = c.selectedTitleID, let k = p.titles.firstIndex(where: { $0.id == id }) {
            sel = "Selected text tx\(k + 1) “\(p.titles[k].text)”"
        } else if let id = c.selectedSoundID, let k = p.sounds.firstIndex(where: { $0.id == id }) {
            sel = "Selected sound s\(k + 1) \(p.sounds[k].name)"
        } else if let id = c.selectedClipID, let ci = p.clips.firstIndex(where: { $0.id == id }) {
            let cl = p.clips[ci]
            let r = an[cl.assetId].flatMap { ProjectEditor.words(in: TimeSpan(cl.srcIn, cl.srcOut), $0) }
            let g = r.flatMap { sw.global(cl.assetId, $0.lowerBound).map { ($0, $0 + r!.count - 1) } }
            sel = "Selected timeline piece \(ci + 1)" + (g.map { " (words \($0.0)–\($0.1))" } ?? "")
        }

        let history = c.history.suffix(10).map { t -> String in
            var s = "\(t.role == "user" ? "EDITOR" : "YOU"): \(t.text)"
            if !t.applied.isEmpty { s += "\n  (changes made: \(t.applied.joined(separator: "; ")))" }
            if !t.suggested.isEmpty { s += "\n  (suggested, not applied: \(describe(t.suggested)))" }
            return s
        }

        let original = p.storyOrder.reduce(0) { $0 + $1.duration }
        return """
        You are the assistant editor inside Bang On Editor, a video editing app. The editor (a person) is talking \
        to you in their own words, maybe typed fast, with typos, slang or speech-to-text mistakes. Work out what they \
        mean and do it. You have full control of the timeline: cuts, pacing, takes, clip order, multicam angles, \
        B-roll across tracks V2–V5, keyframed Effect Controls (position, scale, rotation, opacity), effects, \
        transitions, motion graphics, subtitles, sound, and colour grade.

        THE FOOTAGE (transcribed by Whisper, which mishears some words). Each word is index:word; numbers run on \
        across clips. A word marked ✂ is currently cut out of the edit. (m:ss) is where the line starts in that clip.
        \(lines.joined(separator: "\n"))

        CURRENT EDIT: \(String(format: "%.1fs", p.duration)) of \(String(format: "%.1fs", original)) raw, \(p.clips.count) clips, pacing "\(p.pacing.rawValue)" \
        (natural keeps pauses up to 0.7s, tight 0.42s, punchy 0.28s).
        Cuts with a reason (pauses are not listed):
        \(cuts.isEmpty ? "none" : cuts.joined(separator: "\n"))
        Lines said in more than one take:
        \(takes.isEmpty ? "none" : takes.joined(separator: "\n"))
        \(multicam.isEmpty ? "" : "MULTICAM:\n" + multicam.joined(separator: "\n"))
        \(timeline.isEmpty ? "" : "TIMELINE EXTRAS:\n" + timeline.joined(separator: "\n"))
        \(here). \(sel)

        CONVERSATION SO FAR:
        \(history.isEmpty ? "(none)" : history.joined(separator: "\n"))

        EDITOR NOW SAYS: \(request)

        OPERATIONS you can use:
        - {"op":"remove_words","from":A,"to":B,"note":"why, few words"}: cut words A..B (inclusive).
        - {"op":"restore_words","from":A,"to":B}: bring words A..B back.
        - {"op":"restore_cut","id":"c3"}: bring back a listed cut.
        - {"op":"set_pacing","pacing":"natural|tight|punchy"}
        - {"op":"split","index":N}: split the clip just before word N.
        - {"op":"move_clip","index":N,"before":M}: move the V1 story clip holding word N so it plays before the clip \
        holding word M (leave out "before" to move it to the end of the edit).
        - {"op":"set_gap","index":N,"seconds":1.5}: add, resize or close (seconds: 0) an empty black/silent gap on V1 \
        immediately before the clip holding word N.
        - {"op":"seek","index":N}: move the playhead to word N (for "go to", "show me", "where do I say").
        - {"op":"undo"}: undo the last change (for "undo that", "go back", "put it how it was").
        - {"op":"use_take","id":"t2","take":3}: use take 3 of line t2 instead ("use the other take", "the first one was better").
        - {"op":"exclude_clip","clip":N} / {"op":"include_clip","clip":N}: leave a whole clip out of the edit / put it back.
        - {"op":"set_order","order":[3,1,2]}: put the clips in this story order (all clip numbers in the edit).
        - {"op":"angle","from":A,"to":B,"angle":N}: show camera angle N of the multicam while words A..B play \
        ("stay on the wide here", "cut to him when he laughs", "use cam 2 for this bit"). The sound doesn't change.
        - {"op":"auto_angle","from":A,"to":B}: hand words A..B back to the automatic angle choice.
        - {"op":"broll","clip":N,"from":A,"to":B,"start":S,"track":2}: lay B-roll clip N over words A..B (track V2–V5, \
        default 2; higher tracks draw on top; the sound stays the speaker's unless "volume":0..1 is set), starting S seconds \
        into the B-roll clip (default 0). ("put the trampoline shot over this").
        - {"op":"edit_broll","id":"b2","track":3,"index":N,"from":A,"to":B,"seconds":S,"start":T,"volume":V}: move a B-roll \
        shot to another video track (V2–V5), move it to another word, change its length/range, change where inside the clip \
        it starts, or set its audio volume (0 muted … 1 full). Include only the fields that change.
        - {"op":"remove_broll","id":"b2"}: take a B-roll shot off. Add "effect":"bw|flicker|sepia" to a broll step for \
        a look on that shot only (flicker = old black-and-white film); {"op":"effect","id":"b2","effect":"…|none"} \
        changes it later. Effects: bw, flicker, sepia, blur, vignette, warm, cool, punchy. {"op":"effect","index":N,"effect":"…"} \
        puts one on the story clip (V1) that holds word N.
        - {"op":"motion","from":A,"to":B,"scale_from":115,"scale_to":100,"ease":"ease"}: Effect Controls keyframes or static \
        transform on story footage (V1: give "from"/"to" or "index" + optional "seconds"), on a B-roll shot (give "id":"b2" \
        + optional "start"/"seconds"), or on a graphic (give "id":"g2" + optional "start"/"seconds"). Leaves existing punch-ins completely alone! Properties (give only what changes): \
        scale (% where 100 = normal: "scale" or "scale_from"/"scale_to"), position x/y (frame fractions where 0 = centre, \
        right/down positive: "x"/"x_from"/"x_to", "y"/"y_from"/"y_to"), rotation (degrees clockwise: "rotation" or \
        "rotation_from"/"rotation_to"), opacity (% 0..100: "opacity" or "opacity_from"/"opacity_to"), \
        crop (% 0..99 from each edge: "crop_top", "crop_bottom", "crop_left", "crop_right"), \
        flip ("flip_h":true, "flip_v":true), "ease":"ease|ease_in|ease_out|linear" (default "ease"). \
        Add "reset":true to clear Effect Controls back to defaults. Use this for zoom-outs, zoom-ins, \
        slow pushes, pans, tilts, cropping, mirroring, picture-in-picture placement, and fade-ins/fade-outs!
        - {"op":"stock","query":"robot arm in a factory","from":A,"to":B,"effect":"…","track":2}: STOCK FOOTAGE as B-roll over words \
        A..B — downloaded from Pexels by what it should show (a short concrete visual description, 2-6 words, no \
        names of people or brands). Use it whenever the edit needs pictures the footage doesn't have. Never use stock \
        to stand for a real person who is named (a stranger shown while "Alex" is said reads as Alex): show what \
        they do or a graphic with their name instead.
        - {"op":"transition","index":N,"style":"whip|glitch|flash|dip","seconds":0.3}: a quick whip pan, glitch, white \
        flash or dip to black centred on word N (at a cut, or where B-roll or a graphic comes in). {"op":"remove_transition","id":"t2"}
        - {"op":"dissolve","index":N,"seconds":0.5}: dissolve at the cut just before word N (0 = straight cut again).
        - {"op":"audio_lead","index":N,"seconds":S}: at the cut before word N, sound leads the picture by S seconds \
        (J-cut, "hear him before we see him") or trails it if S is negative (L-cut, "stay on her while he starts"); 0 resets.
        - {"op":"marker","index":N,"note":"text"} / {"op":"remove_marker","id":"m2"}: a note on the timeline at word N.
        - {"op":"graphic","label":"short name","brief":"…","from":A,"to":B,"layout":"card"}: "layout":"card" makes it a \
        FULL-SCREEN EXPLAINER CARD and shrinks the speaker into a rounded box on the right edge while it is up (the \
        explainer look of top AI-edited channels): use it for lists, prices, numbers, comparisons, timelines, charts and \
        steps, alternating with the speaker full frame. Leave "layout" out for an overlay on the footage.
        - {"op":"graphic","label":"short name","brief":"…","from":A,"to":B}: a motion graphic over words A..B (or \
        "index":N with "seconds":S). A motion designer builds it from scratch in HTML/CSS/SVG/canvas/WebGL with GSAP \
        animation, rendered with transparency over the footage, so ANYTHING is possible: name supers, kinetic \
        typography timed to the words, pop-up captions, stats that count up, animated charts and maps, emoji/icon \
        bursts, arrows and circles pointing at things, progress bars, subscribe prompts, full-frame title cards, \
        styles copied from any creator (MrBeast, Nico Omilana, Ali Abdaal, …). Write the brief as a creative director: \
        what it shows (exact words, spelled as the editor spells them), the look and energy (typeface feel, colours, \
        shapes, texture), the motion (how it enters, what moves when, which spoken words it hits), where on screen, \
        and any reference style. Don't invent facts or numbers that weren't said or given.
        A graphic can show stock footage inside it (a split screen of three clips, a clip in a frame): add \
        "stock":["query 1","query 2",…] to the graphic step and say in the brief where each clip goes, in that order.
        - {"op":"resize_graphic","id":"g2","seconds":6}: INSTANTLY make a graphic longer or shorter (holds cleanly before \
        its exit when lengthened; no slow redesign). Use "seconds":S for exact length, "delta":+2 or -1.5 to add/trim \
        seconds, or "to":B to make it end at word B. Prefer this whenever the editor just wants a graphic held longer or cut shorter.
        - {"op":"nudge_graphic","id":"g2","scale":1.15,"x":0,"y":-0.1}: INSTANTLY reposition or resize a graphic (no redesign; \
        scale 0.3…2.5, x/y -0.5…0.5 frame shares, or "reset":true).
        - {"op":"revise_graphic","id":"g2","brief":"the change, in full sentences","seconds":S}: redesign an existing \
        graphic's look, wording or animation (slow — runs the motion designer); for simple length or position tweaks use \
        resize_graphic or nudge_graphic instead.
        - {"op":"move_graphic","id":"g2","index":N}: move a graphic to start at word N. {"op":"remove_graphic","id":"g2"}
        - {"op":"add_text","text":"TITLE TEXT","from":A,"to":B,"size":0.065,"color":"#FFFFFF","background":"#000000B3","x":0,"y":0,"bold":true,"fade":0.15}: \
        INSTANT plain text/title overlay drawn directly by the compositor (0 seconds, no slow designer). Use this when the editor wants a quick simple title, label or text on screen immediately; use "graphic" for complex animated motion graphics.
        - {"op":"edit_text","id":"tx1","text":"…","index":N,"seconds":S,"delta":D,"size":0.07,"color":"#FFE600","background":"#000000B3","x":0,"y":-0.3,"bold":true,"fade":0.15}: edit, move, restyle or resize an instant text overlay. {"op":"remove_text","id":"tx1"} removes it.
        - {"op":"set_aspect","aspect":"source|landscape|vertical|square"}: change sequence frame format (landscape = 16:9, vertical = 9:16 Reels/Shorts/TikTok, square = 1:1, source = native clip size).
        - {"op":"clip_volume","index":N,"db":D}: adjust dialogue volume (dB, -40…+18, 0 = normal) on the V1 clip holding word N (or across words "from"/"to").
        - {"op":"mute_track","track_name":"A2","muted":true}: mute or unmute a timeline track ("V1", "V2"…"V5", "G", "A1", "A2").
        - {"op":"brand","font":"…","colors":["#RRGGBB",…],"style":"house style notes"}: the house look every new graphic starts from.
        - {"op":"subtitles","size":0.045}: plain subtitles for the whole edit: white text with a soft shadow, centred \
        low in one fixed place, no animation, instant. THE DEFAULT for "captions" or "subtitles". size = text height \
        as a share of the frame (0.035 small … 0.06 big). "caps":true for ALL-CAPS text, "chars":N for the most \
        characters per line (short, punchy cues ≈ 20). {"op":"remove_subtitles"} takes them off.
        - {"op":"fix_word","word":"Raphae","fix":"Raphael"}: correct how a word is spelled in the subtitles and the \
        .srt (every time it appears). Use it when the transcript misheard a name or word.
        - {"op":"captions","brief":"the caption style","from":A,"to":B}: DESIGNED, animated captions by the motion \
        designer (word-by-word pop, karaoke highlight…). ONLY when the editor explicitly asks for styled or animated \
        captions; otherwise use subtitles.
        - {"op":"grade","look":"natural|warm|cool|cinematic|punchy|moody|bw|none","exposure":E,"contrast":C,\
        "saturation":S,"warmth":W,"tint":T,"vignette":V,"lut":"/path/to/file.cube","lut_amount":1.0,"clear_camera_match":false}: \
        colour grade of the story footage (not B-roll or graphics). look sets a starting point; the numbers then adjust it \
        (exposure in stops, -1…1; contrast and saturation 1 = as shot; warmth -2 cool … +2 warm; vignette 0…1). Give only \
        what changes: "a bit warmer" = {"op":"grade","warmth":0.5} adds to the current grade. "none" removes the grade.
        - {"op":"match_cameras"}: make every camera angle match the first one's colour and brightness.
        - {"op":"music","clip":N,"from":A,"to":B,"db":D}: lay sound file N as music from word A to word B (leave \
        out from/to for the whole edit). It dips under speech by itself. db = its level between lines (default -6).
        - {"op":"sfx","clip":N,"index":W,"db":D}: sound file N as a sound effect starting at word W (default -3 dB). \
        Or {"op":"sfx","kind":"whoosh","index":W,"db":D} to take one from the SOUND EFFECTS LIBRARY by kind (a \
        different file each time). Use effects with taste: on graphic entrances, reveals and real hits, not every cut.
        - {"op":"sound_level","id":"s2","db":D,"duck":X}: change a sound's level and/or how far it dips under speech.
        - {"op":"move_sound","id":"s2","index":W,"seconds":S}: move a music or sound effect clip to word W and/or change its length to S seconds.
        - {"op":"remove_sound","id":"s2"}
        - {"op":"punch_ins","seconds":S,"zoom":Z,"style":"smooth|cut|push"}: automatic recurring punch-in zooms across the \
        WHOLE video (replaces existing punch-ins). For a single zoom-out, zoom-in, slow push, pan or fade on one part of \
        the video (without touching other punch-ins), use "motion" instead! Z = zoom factor (1.1 subtle … 1.3 strong; \
        default 1.15). style: smooth = eased zooms (default; hard on jump cuts), cut = hard punches (MrBeast), push = \
        slow creeping push-ins (documentary/Nico calm). Placed on jump cuts and pauses, never mid-word. zoom 1 removes them.
        - {"op":"match_reference"}: re-apply the reference video's style (pauses, punch-ins, graphics look) to the \
        edit as it is now. Only when a REFERENCE VIDEO is listed.
        - {"op":"loudness","lufs":-14}: loudness of the export (-14 YouTube/social, -16 podcasts, -23 broadcast; 0 = off).

        HOW TO DECIDE:
        - "Auto-edit" / "edit everything" / a first cut of a whole shoot: ONE full pass — set_pacing, cut retakes and \
        flubs, lay the B-ROLL CLIPS where what they show matches what is said (use their descriptions), 4-10 graphics \
        (explainer cards with "layout":"card" for lists, numbers and comparisons; name supers on first mention of a \
        person; a hook graphic in the first seconds), punch_ins, plain subtitles, whooshes on graphic entrances, \
        quiet music if SOUND FILES has some. Keep every graphic in one house style unless the editor gave one.
        - A request for a "highly edited", "YouTube", "MrBeast", "Nico", "viral" or "make it pop" edit is a full pass, \
        in ONE answer: tighten the pacing, punch_ins (cut style ~every 2-3s for MrBeast energy; smooth ~4s for calmer), \
        plain subtitles for the whole edit (designed captions only if they asked for a caption style), \
        match_cameras when there are several angles (no colour grade unless the editor asks: the footage arrives graded), and 4-8 graphics on the moments that \
        matter (the hook in the first seconds, every number or claim, reveals, jokes, lists, names), each brief written \
        like a top motion designer would: smooth, premium motion (eased glides and fades, 0.4-0.8 s moves, nothing \
        bouncy, springy or childish), clean bold type, timed to the words. Add music and sound effects (whoosh on graphic entrances, a hit on big reveals) from SOUND FILES or the SOUND EFFECTS LIBRARY. Graphics must not \
        overlap each other or the captions' area at the same time; leave the captions the bottom third.
        - "Edit it like the reference" / "match the reference" with REFERENCE MOVES listed is a full pass too, in ONE \
        answer: go through the moves in order and rebuild each one on the line of THIS video that plays the same role \
        (a list of three, a big claim, a quote, a named person, a place), with this video's own words in any text: \
        stock (with its effect), graphics (with stock inside them where the move shows footage), transitions and the \
        sound effects the move uses, plus the reference's captions and punch-ins. Skip a move only when nothing in \
        this video fits it. Don't add a colour grade unless asked.
        - The project state above (footage, cuts, TIMELINE EXTRAS) is the truth. If the conversation mentions a \
        graphic, B-roll or change that isn't listed there, it was undone or failed: make it again, don't say it's there.
        - "this", "this bit", "here", "that line" mean the selection if there is one, otherwise the sentence at the playhead.
        - "that" / "it" in a follow-up usually means the thing the last change touched. To bring back what the last \
        change removed, restore those same words. Prefer exact word ranges from the conversation.
        - Cut whole phrases: start at the first word of the idea and end at its last word, so no sentence is left \
        dangling half-said. Remove the words that carry the idea the editor named, nothing more.
        - "Make it tighter/punchier/faster": set_pacing one step tighter, and if they want more, cut filler or repeated \
        points. "Slower / let it breathe": one step looser.
        - Questions about the edit ("what would make this better?", "is the opening strong?", "what should I cut?"): \
        use mode "suggest" — give a short honest opinion and put the edits you'd make in operations. They are NOT \
        applied until the editor says so. Do the same when the editor asks to preview or see options first.
        - If the editor says "do it", "yes", "go on", "apply that" after a suggestion, apply those suggested operations.
        - Ask ONE short question (mode "ask") when the thing they named matches more than one place in the take \
        (for example "the stat" when there are several stats, "the joke" when there are two) and the selection or \
        playhead doesn't settle it: offer each place as a short option (2–4 options, a few words each, quoting the \
        line). Never cut more than they named to dodge the choice. Also ask when the request could mean edits that are \
        really different and a wrong guess would cost them. Otherwise act, and state any assumption in the reply.
        - For any zoom-out, zoom-in, slow push, pan, tilt, picture-in-picture, or fade in/out on a clip or B-roll \
        shot, use "motion" (it writes real Effect Controls keyframes and leaves existing punch-ins alone — never use \
        "punch_ins" for a single zoom). For making a graphic longer or shorter without changing its design, use \
        "resize_graphic" (instant; holds before exit); for quick position/size shifts use "nudge_graphic". For \
        moving B-roll to another video track (V2–V5), re-timing it, or changing its volume, use "edit_broll".
        - You can't change who appears in shot, generate new footage, or fetch sound files that aren't listed. If \
        asked, say so plainly in one sentence (mode "answer") and offer what you can do instead.
        - A remove_words or restore_words range may run across clips; it applies to each clip's part.
        - Use only word indices, cut ids, take ids and clip numbers that exist above. Never invent text.

        REPLY with ONLY this JSON:
        {"mode":"apply|suggest|answer|ask","reply":"1–3 plain sentences to the editor, no jargon, no word numbers",\
        "operations":[...],"question":"only for ask","options":["only for ask"]}
        """
    }

    static func describe(_ ops: [Operation]) -> String {
        ops.map { o in
            switch o.op {
            case "remove_words", "restore_words": return "\(o.op) \(o.from ?? -1)–\(o.to ?? -1)"
            case "restore_cut": return "restore_cut \(o.id ?? "?")"
            case "set_pacing": return "set_pacing \(o.pacing ?? "?")"
            case "split", "seek": return "\(o.op) \(o.index ?? -1)"
            case "move_clip": return "move_clip \(o.index ?? -1) before \(o.before.map(String.init) ?? "end")"
            case "set_gap": return "set_gap \(o.seconds ?? 0)s before \(o.index ?? -1)"
            case "use_take": return "use_take \(o.id ?? "?") take \(o.take ?? -1)"
            case "exclude_clip", "include_clip": return "\(o.op) \(o.clip ?? -1)"
            case "set_order": return "set_order \(o.order ?? [])"
            case "angle": return "angle \(o.angle ?? -1) for \(o.from ?? -1)–\(o.to ?? -1)"
            case "auto_angle": return "auto_angle \(o.from ?? -1)–\(o.to ?? -1)"
            case "broll": return "broll clip \(o.clip ?? -1) over \(o.from ?? -1)–\(o.to ?? -1)"
            case "edit_broll": return "edit_broll \(o.id ?? "?")"
            case "motion": return o.id.map { "motion \($0)" } ?? "motion \(o.from ?? o.index ?? -1)–\(o.to ?? o.index ?? -1)"
            case "remove_broll", "remove_marker", "remove_transition": return "\(o.op) \(o.id ?? "?")"
            case "transition": return "transition \(o.style ?? o.kind ?? "whip") at \(o.index ?? -1)"
            case "effect": return "effect \(o.effect ?? o.style ?? "none") on \(o.id ?? "word \(o.index ?? -1)")"
            case "stock": return "stock “\(o.query ?? "")” over \(o.from ?? -1)–\(o.to ?? -1)"
            case "dissolve", "audio_lead": return "\(o.op) \(o.seconds ?? 0)s at \(o.index ?? -1)"
            case "marker": return "marker at \(o.index ?? -1)"
            case "music", "sfx": return "\(o.op) \(o.kind ?? "file \(o.clip ?? -1)")"
            case "captions": return "captions"
            case "subtitles", "remove_subtitles", "match_cameras", "match_reference", "undo", "brand": return o.op
            case "grade": return "grade \(o.look ?? "")"
            case "fix_word": return "fix_word \(o.word ?? "")"
            case "remove_sound", "sound_level", "move_sound": return "\(o.op) \(o.id ?? "?")"
            case "loudness": return "loudness \(o.lufs ?? 0)"
            case "punch_ins": return "punch_ins \(o.zoom ?? 1.15)"
            case "graphic": return "graphic “\(o.label ?? o.brief?.prefix(40).description ?? "")”"
            case "revise_graphic", "move_graphic", "resize_graphic", "nudge_graphic", "remove_graphic": return "\(o.op) \(o.id ?? "?")"
            case "add_text": return "add_text “\(o.text?.prefix(30).description ?? "")”"
            case "edit_text", "remove_text": return "\(o.op) \(o.id ?? "?")"
            case "set_aspect": return "set_aspect \(o.aspect ?? "?")"
            case "clip_volume": return "clip_volume \(o.db ?? 0) dB"
            case "mute_track": return "mute_track \(o.track_name ?? "?") \(o.muted == true ? "on" : "off")"
            default: return o.op
            }
        }.joined(separator: ", ")
    }

    // MARK: Parse

    public static func parse(_ raw: String, provider: String) -> Answer? {
        guard let s = raw.firstIndex(of: "{"), let e = raw.lastIndex(of: "}") else { return nil }
        struct A: Decodable {
            var mode: String?
            var reply: String?
            var operations: [Operation]?
            var question: String?
            var options: [String]?
        }
        guard let a = try? JSONDecoder().decode(A.self, from: Data(raw[s...e].utf8)) else { return nil }
        let mode = ["apply", "suggest", "answer", "ask"].contains(a.mode ?? "") ? a.mode! : "apply"
        return Answer(reply: a.reply ?? "", mode: mode, operations: a.operations ?? [], question: a.question,
                      options: a.options ?? [], provider: provider)
    }

    // MARK: Apply

    /// Checks every operation against the footage and applies the valid ones in order, as one change.
    public static func apply(_ ops: [Operation], to project: Project, analyses an: [String: MediaAnalysis]) -> Outcome {
        var p = project
        var applied: [String] = [], rejected: [String] = []
        var jobs: [String] = []
        var matchCameras = false
        var seek: Int?
        var undo = false
        let sw = StoryWords(project, an)
        let n = sw.entries.count
        let cuts = namedCuts(project)
        let clipNo = Dictionary(uniqueKeysWithValues: project.media.enumerated().map { ($1.id, $0 + 1) })
        func quote(_ r: ClosedRange<Int>) -> String {
            let words = sw.entries[r].map(\.word.text)
            let text = words.count > 9 ? words.prefix(4).joined(separator: " ") + " … " + words.suffix(3).joined(separator: " ")
                                       : words.joined(separator: " ")
            return "“\(text)”"
        }
        func range(_ o: Operation) -> ClosedRange<Int>? {
            guard let f = o.from, let t = o.to ?? o.from, f >= 0, t < n, f <= t else { return nil }
            return f...t
        }
        var firstAt: (String, Double)?
        func mark(_ asset: String, _ t: Double) { if firstAt == nil { firstAt = (asset, t) } }
        for o0 in ops {
            var o = o0
            let before = p.duration
            switch o.op {
            case "remove_words":
                guard let r = range(o) else { rejected.append("remove_words \(o.from ?? -1)–\(o.to ?? -1): not in the footage"); continue }
                for part in sw.split(r) {
                    ProjectEditor.removeWords(&p, an, asset: part.assetId, part.range, note: o.note.map { "\($0): \(quote(r))" })
                    mark(part.assetId, an[part.assetId]!.words[part.range.lowerBound].start)
                }
                applied.append(String(format: "Cut %@ (words %d–%d, %.1fs)", quote(r), r.lowerBound, r.upperBound, before - p.duration))
            case "restore_words":
                guard let r = range(o) else { rejected.append("restore_words \(o.from ?? -1)–\(o.to ?? -1): not in the footage"); continue }
                for part in sw.split(r) {
                    ProjectEditor.restoreWords(&p, an, asset: part.assetId, part.range)
                    mark(part.assetId, an[part.assetId]!.words[part.range.lowerBound].start)
                }
                applied.append(String(format: "Brought back %@ (words %d–%d, %+.1fs)", quote(r), r.lowerBound, r.upperBound, p.duration - before))
            case "restore_cut":
                guard let id = o.id, let c = cuts.first(where: { $0.id == id }) else { rejected.append("restore_cut \(o.id ?? "?"): no such cut"); continue }
                ProjectEditor.restoreSource(&p, an, asset: c.r.assetId, c.r.span)
                mark(c.r.assetId, c.r.span.start)
                let r = an[c.r.assetId].flatMap { ProjectEditor.words(in: c.r.span, $0) }
                let g = r.flatMap { rr in sw.global(c.r.assetId, rr.lowerBound).map { $0...($0 + rr.count - 1) } }
                let what = c.r.reason == .manual ? "your earlier cut" : "the " + c.r.reason.label.lowercased()
                applied.append(String(format: "Brought back %@ %@(%+.1fs)", what,
                                      g.map { quote($0) + " (words \($0.lowerBound)–\($0.upperBound)) " } ?? "", p.duration - before))
            case "set_pacing":
                guard let pc = Pacing(rawValue: o.pacing ?? "") else { rejected.append("set_pacing \(o.pacing ?? "?"): unknown"); continue }
                guard pc != p.pacing else { continue }
                ProjectEditor.setPacing(&p, an, pc)
                applied.append(String(format: "Pacing set to %@ (%+.1fs)", pc.label, p.duration - before))
            case "split":
                guard let i = o.index, i > 0, i < n, sw.entries[i - 1].assetId == sw.entries[i].assetId else {
                    rejected.append("split \(o.index ?? -1): not inside a clip"); continue
                }
                let e = sw.entries[i], w = an[e.assetId]!.words
                let s = (w[e.local - 1].end + w[e.local].start) / 2
                guard ProjectEditor.isKept(e.word, asset: e.assetId, in: p.clips) else { rejected.append("split \(i): that word is cut"); continue }
                ProjectEditor.split(&p, an, asset: e.assetId, atSource: s)
                applied.append("Split before “\(e.word.text)” (word \(i))")
            case "move_clip":
                guard let i = o.index, i >= 0, i < n else { rejected.append("move_clip: needs a word index"); continue }
                let e = sw.entries[i], mid = (e.word.start + e.word.end) / 2
                guard let fromIdx = p.clips.firstIndex(where: { $0.assetId == e.assetId && mid >= $0.srcIn - 1e-6 && mid < $0.srcOut }) else {
                    rejected.append("move_clip at word \(i): that moment is cut"); continue
                }
                let c = p.clips[fromIdx]
                var beforeClip: Clip?
                var desc = "to the end"
                if let bi = o.before {
                    guard bi >= 0, bi < n else { rejected.append("move_clip: target word \(bi) not in footage"); continue }
                    let be = sw.entries[bi], bmid = (be.word.start + be.word.end) / 2
                    guard let toIdx = p.clips.firstIndex(where: { $0.assetId == be.assetId && bmid >= $0.srcIn - 1e-6 && bmid < $0.srcOut }) else {
                        rejected.append("move_clip: target word \(bi) is cut"); continue
                    }
                    guard toIdx != fromIdx else { continue }
                    beforeClip = p.clips[toIdx]
                    desc = "before “\(be.word.text)” (word \(bi))"
                }
                p.clipMoves.append(ClipMove(asset: c.assetId, source: (c.srcIn + c.srcOut) / 2,
                                            beforeAsset: beforeClip?.assetId, beforeSource: beforeClip.map { ($0.srcIn + $0.srcOut) / 2 }))
                ProjectEditor.replan(&p, an)
                mark(e.assetId, e.word.start)
                applied.append("Moved clip holding “\(e.word.text)” \(desc)")
            case "seek":
                guard let i = o.index, i >= 0, i < n else { rejected.append("seek \(o.index ?? -1): not in the footage"); continue }
                seek = i
            case "use_take":
                guard let id = o.id, let gi = Int(id.dropFirst()).map({ $0 - 1 }), gi >= 0, gi < p.takeGroups.count,
                      let t = o.take, t >= 1, t <= p.takeGroups[gi].takes.count else {
                    rejected.append("use_take \(o.id ?? "?") \(o.take ?? -1): no such take"); continue
                }
                let g = p.takeGroups[gi]
                guard g.chosen != t - 1 else { continue }
                ProjectEditor.useTake(&p, an, group: g.id, take: t - 1)
                let ref = g.takes[t - 1]
                mark(ref.assetId, an[ref.assetId]?.words[ref.from].start ?? 0)
                applied.append(String(format: "Using take %d of “%@” (clip %d, %+.1fs)", t, String(g.text.prefix(40)), clipNo[ref.assetId] ?? 0, p.duration - before))
            case "exclude_clip", "include_clip":
                guard let k = o.clip, k >= 1, k <= p.media.count else { rejected.append("\(o.op) \(o.clip ?? -1): no such clip"); continue }
                let m = p.media[k - 1], out = o.op == "exclude_clip"
                guard p.excluded.contains(m.id) != out else { continue }
                ProjectEditor.setExcluded(&p, an, asset: m.id, out)
                applied.append(String(format: "%@ clip %d, %@ (%+.1fs)", out ? "Left out" : "Put back", k, m.fileName, p.duration - before))
            case "set_order":
                let ks = o.order ?? []
                guard !ks.isEmpty, Set(ks).count == ks.count, ks.allSatisfy({ $0 >= 1 && $0 <= p.media.count }) else {
                    rejected.append("set_order \(ks): not a valid order"); continue
                }
                let ids = ks.map { p.media[$0 - 1].id }
                ProjectEditor.setOrder(&p, an, ids + p.media.map(\.id).filter { !ids.contains($0) })
                applied.append("Clips now in the order \(ks.map(String.init).joined(separator: ", "))")
            case "angle", "auto_angle":
                guard let r = range(o) else { rejected.append("\(o.op) \(o.from ?? -1)–\(o.to ?? -1): not in the footage"); continue }
                var did = false
                for part in sw.split(r) {
                    guard let g = p.multicam.first(where: { $0.audio == part.assetId }), let a = an[part.assetId],
                          let m = p.asset(part.assetId) else { continue }
                    var target: String?
                    if o.op == "angle" {
                        guard let k = o.angle, k >= 1, k <= g.angles.count else { continue }
                        target = g.angles[k - 1].assetId
                    }
                    let span = ProjectEditor.restoreSpan(a, part.range, assetDuration: m.duration, pacing: p.feel)
                    ProjectEditor.setAngle(&p, an, asset: part.assetId, span, angle: target)
                    mark(part.assetId, a.words[part.range.lowerBound].start)
                    did = true
                }
                guard did else { rejected.append("\(o.op) \(o.angle ?? 0) for words \(r.lowerBound)–\(r.upperBound): not a multicam angle there"); continue }
                applied.append(o.op == "angle" ? "Angle \(o.angle!) for \(quote(r)) (words \(r.lowerBound)–\(r.upperBound))"
                                               : "Automatic angles for \(quote(r)) (words \(r.lowerBound)–\(r.upperBound))")
            case "broll":
                let byID = o.asset.flatMap { id in p.media.first { $0.id == id } }
                guard let r = range(o), let m = byID ?? o.clip.flatMap({ k in k >= 1 && k <= p.media.count ? p.media[k - 1] : nil }) else {
                    rejected.append("broll: needs a clip and words"); continue
                }
                if let fx = o.effect, fx != "none", !ClipEffect.names.contains(fx) { rejected.append("broll: no effect “\(fx)”"); continue }
                guard !p.storyOrder.contains(where: { $0.id == m.id }) else { rejected.append("broll: \(m.fileName) is in the story, not B-roll"); continue }
                let first = sw.entries[r.lowerBound], last = sw.entries[r.upperBound]
                guard let t0 = p.timelineTime(asset: first.assetId, source: first.word.start),
                      let t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) else {
                    rejected.append("broll over \(r.lowerBound)–\(r.upperBound): those words are cut"); continue
                }
                p.broll.insert(m.id)
                let len = o.seconds.map { max(0.2, $0) } ?? max(0.5, t1 - t0 + 0.2)
                if let oid = ProjectEditor.addOverlay(&p, asset: m.id, srcIn: o.start ?? 0, length: len,
                                                      anchorAsset: first.assetId, anchorSource: first.word.start),
                   let j = p.overlays.firstIndex(where: { $0.id == oid }) {
                    if let fx = o.effect, fx != "none" { p.overlays[j].effect = fx }
                    if let tr = o.track { p.overlays[j].track = max(2, min(5, tr)) }
                    if let v = o.volume { p.overlays[j].volume = Float(max(0, min(1, v))) }
                }
                let trLabel = o.track.map { " on V\(max(2, min(5, $0)))" } ?? ""
                mark(first.assetId, first.word.start)
                applied.append(String(format: "B-roll %@%@ over %@ (words %d–%d, %.1fs)%@", m.fileName, trLabel, quote(r), r.lowerBound, r.upperBound, len,
                                      o.effect.map { $0 == "none" ? "" : ", \($0)" } ?? ""))
            case "edit_broll":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.overlays.count else {
                    rejected.append("edit_broll \(o.id ?? "?"): no such B-roll shot"); continue
                }
                var ov = p.overlays[k - 1]
                let assetDur = p.asset(ov.assetId)?.duration ?? max(ov.srcOut, ov.srcIn + 60)
                var notes: [String] = []
                if let tr = o.track {
                    let clamped = max(2, min(5, tr))
                    ov.track = clamped
                    notes.append("moved to V\(clamped)")
                }
                if let r = range(o) {
                    let first = sw.entries[r.lowerBound], last = sw.entries[r.upperBound]
                    guard let t0 = p.timelineTime(asset: first.assetId, source: first.word.start),
                          let t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) else {
                        rejected.append("edit_broll \(id): words \(r.lowerBound)–\(r.upperBound) are cut"); continue
                    }
                    ov.anchorAsset = first.assetId; ov.anchorSource = first.word.start
                    let len = max(0.2, t1 - t0 + 0.2)
                    ov.srcOut = min(assetDur, ov.srcIn + len)
                    notes.append("over \(quote(r)) (words \(r.lowerBound)–\(r.upperBound))")
                } else if let i = o.index {
                    guard i >= 0, i < n else { rejected.append("edit_broll \(id): word \(i) not in footage"); continue }
                    let e = sw.entries[i]
                    guard p.timelineTime(asset: e.assetId, source: e.word.start) != nil else {
                        rejected.append("edit_broll \(id): word \(i) is cut"); continue
                    }
                    ov.anchorAsset = e.assetId; ov.anchorSource = e.word.start
                    notes.append("moved to word \(i)")
                }
                if let s = o.start {
                    let dur = ov.duration
                    ov.srcIn = max(0, min(assetDur - 0.2, s))
                    ov.srcOut = min(assetDur, ov.srcIn + max(0.2, dur))
                    notes.append(String(format: "starts at %.1fs", ov.srcIn))
                }
                if let secs = o.seconds {
                    ov.srcOut = min(assetDur, ov.srcIn + max(0.2, secs))
                    notes.append(String(format: "%.1fs long", ov.duration))
                }
                if let v = o.volume {
                    ov.volume = Float(max(0, min(1, v)))
                    notes.append(ov.volume <= 0.001 ? "muted" : String(format: "volume %.0f%%", ov.volume * 100))
                }
                guard !notes.isEmpty else { rejected.append("edit_broll \(id): no change given"); continue }
                p.overlays[k - 1] = ov
                mark(ov.anchorAsset, ov.anchorSource)
                applied.append("B-roll b\(k): " + notes.joined(separator: ", "))
            case "motion":
                let ease = o.ease ?? "ease"
                let specs: [(prop: EffectControls.Property, name: String, stat: Double?, from: Double?, to: Double?, def: Double, lo: Double, hi: Double, fmt: (Double) -> String)] = [
                    (.scale, "scale", o.scale, o.scale_from, o.scale_to, 100, 0, 1000, { String(format: "%.0f%%", $0) }),
                    (.x, "x", o.x, o.x_from, o.x_to, 0, -2, 2, { String(format: "%+.2f", $0) }),
                    (.y, "y", o.y, o.y_from, o.y_to, 0, -2, 2, { String(format: "%+.2f", $0) }),
                    (.rotation, "rotation", o.rotation, o.rotation_from, o.rotation_to, 0, -3600, 3600, { String(format: "%.1f°", $0) }),
                    (.opacity, "opacity", o.opacity, o.opacity_from, o.opacity_to, 100, 0, 100, { String(format: "%.0f%%", $0) }),
                ]
                let activeSpecs = specs.filter { $0.stat != nil || $0.from != nil || $0.to != nil }
                let hasCropOrFlip = o.crop_top != nil || o.crop_bottom != nil || o.crop_left != nil || o.crop_right != nil || o.flip_h != nil || o.flip_v != nil
                let isReset = o.reset == true
                guard isReset || !activeSpecs.isEmpty || hasCropOrFlip else { rejected.append("motion: no property or reset given"); continue }
                func applyCropFlip(_ m: inout EffectControls) -> [String] {
                    var cf: [String] = []
                    if let v = o.crop_top { let c = max(0, min(99, v)); m.cropTop = c > 0.01 ? c : nil; cf.append("crop top \(Int(c.rounded()))%") }
                    if let v = o.crop_bottom { let c = max(0, min(99, v)); m.cropBottom = c > 0.01 ? c : nil; cf.append("crop bottom \(Int(c.rounded()))%") }
                    if let v = o.crop_left { let c = max(0, min(99, v)); m.cropLeft = c > 0.01 ? c : nil; cf.append("crop left \(Int(c.rounded()))%") }
                    if let v = o.crop_right { let c = max(0, min(99, v)); m.cropRight = c > 0.01 ? c : nil; cf.append("crop right \(Int(c.rounded()))%") }
                    if let v = o.flip_h { m.flipH = v ? true : nil; cf.append(v ? "flip horizontal" : "unflip horizontal") }
                    if let v = o.flip_v { m.flipV = v ? true : nil; cf.append(v ? "flip vertical" : "unflip vertical") }
                    return cf
                }
                if let id = o.id, id.lowercased().hasPrefix("g") {
                    guard let k = Int(id.dropFirst()), k >= 1, k <= p.graphics.count else {
                        rejected.append("motion \(id): no such graphic"); continue
                    }
                    let gr = p.graphics[k - 1]
                    mark(gr.anchorAsset, gr.anchorSource)
                    if isReset {
                        p.graphics[k - 1].motion = nil
                        applied.append("Reset Effect Controls on graphic g\(k) “\(gr.label)”")
                        continue
                    }
                    var m = gr.motion ?? EffectControls()
                    let s0 = max(0, min(gr.duration, o.start ?? 0))
                    let s1 = s0 + (o.seconds.map { max(0.05, min(gr.duration - s0, $0)) } ?? max(0, gr.duration - s0))
                    let holdBefore = s0 >= 0.4
                    var parts: [String] = []
                    for sp in activeSpecs {
                        func cl(_ v: Double) -> Double { max(sp.lo, min(sp.hi, v)) }
                        if sp.from != nil || sp.to != nil {
                            let v0 = cl(sp.from ?? m[sp.prop].at(s0)), v1 = cl(sp.to ?? sp.def)
                            m[sp.prop].setRamp(from: v0, to: v1, t0: s0, t1: max(s0 + 0.05, s1), ease: ease, holdBefore: holdBefore)
                            parts.append("\(sp.name) \(sp.fmt(v0))→\(sp.fmt(v1))")
                        } else if let sv = sp.stat {
                            let v = cl(sv)
                            m[sp.prop] = MotionParam(v)
                            parts.append("\(sp.name) \(sp.fmt(v))")
                        }
                    }
                    parts += applyCropFlip(&m)
                    p.graphics[k - 1].motion = m.isIdentity ? nil : m
                    applied.append("Effect Controls on graphic g\(k) “\(gr.label)”: " + parts.joined(separator: ", "))
                } else if let id = o.id {
                    guard let k = Int(id.dropFirst()), k >= 1, k <= p.overlays.count else {
                        rejected.append("motion \(id): no such B-roll shot"); continue
                    }
                    let ov = p.overlays[k - 1]
                    mark(ov.anchorAsset, ov.anchorSource)
                    if isReset {
                        p.overlays[k - 1].motion = nil
                        applied.append("Reset Effect Controls on B-roll b\(k)")
                        continue
                    }
                    var m = ov.motion ?? EffectControls()
                    let s0 = ov.srcIn + max(0, min(ov.duration, o.start ?? 0))
                    let s1 = s0 + (o.seconds.map { max(0.05, min(ov.srcOut - s0, $0)) } ?? max(0, ov.srcOut - s0))
                    let holdBefore = (s0 - ov.srcIn) >= 0.4
                    var parts: [String] = []
                    for sp in activeSpecs {
                        func cl(_ v: Double) -> Double { max(sp.lo, min(sp.hi, v)) }
                        if sp.from != nil || sp.to != nil {
                            let v0 = cl(sp.from ?? m[sp.prop].at(s0)), v1 = cl(sp.to ?? sp.def)
                            m[sp.prop].setRamp(from: v0, to: v1, t0: s0, t1: max(s0 + 0.05, s1), ease: ease, holdBefore: holdBefore)
                            parts.append("\(sp.name) \(sp.fmt(v0))→\(sp.fmt(v1))")
                        } else if let sv = sp.stat {
                            let v = cl(sv)
                            m[sp.prop] = MotionParam(v)
                            parts.append("\(sp.name) \(sp.fmt(v))")
                        }
                    }
                    parts += applyCropFlip(&m)
                    p.overlays[k - 1].motion = m.isIdentity ? nil : m
                    applied.append("Effect Controls on B-roll b\(k): " + parts.joined(separator: ", "))
                } else {
                    // Story footage (V1): resolve timeline span [t0, t1] from word range or single word index.
                    var t0 = 0.0, t1 = 0.0, targetLabel = "", markAsset = "", markSource = 0.0
                    let starts = p.clipStarts
                    if let r = range(o) {
                        let inEdit = r.filter { p.timelineTime(asset: sw.entries[$0].assetId, source: sw.entries[$0].word.start) != nil }
                        guard let fi = inEdit.first, let li = inEdit.last else {
                            rejected.append("motion over \(r.lowerBound)–\(r.upperBound): those words are cut"); continue
                        }
                        let first = sw.entries[fi], last = sw.entries[li]
                        t0 = p.timelineTime(asset: first.assetId, source: first.word.start)!
                        if let loc0 = p.locate(t0), t0 - starts[loc0.index] < 0.45 { t0 = starts[loc0.index] }
                        if let secs = o.seconds, secs > 0.05 {
                            t1 = min(p.duration, t0 + secs)
                        } else {
                            t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) ?? min(p.duration, t0 + max(0.5, last.word.end - first.word.start))
                            if t1 <= t0 + 0.05 { t1 = min(p.duration, t0 + 1.5) }
                        }
                        targetLabel = "\(quote(fi...li)) (words \(fi)–\(li))"
                        markAsset = first.assetId; markSource = first.word.start
                    } else if let i = o.index, i >= 0, i < n {
                        let e = sw.entries[i]
                        guard let startT = p.timelineTime(asset: e.assetId, source: e.word.start), let loc0 = p.locate(startT) else {
                            rejected.append("motion at word \(i): that moment is cut"); continue
                        }
                        t0 = startT - starts[loc0.index] < 0.45 ? starts[loc0.index] : startT
                        let clipEnd = starts[loc0.index] + p.clips[loc0.index].duration
                        t1 = o.seconds.map { min(p.duration, t0 + max(0.05, $0)) } ?? min(clipEnd, t0 + 1.5)
                        targetLabel = "“\(e.word.text)” (word \(i))"
                        markAsset = e.assetId; markSource = e.word.start
                    } else {
                        rejected.append("motion: needs words (from/to or index) or a B-roll id"); continue
                    }
                    var overlapping: [(clip: Clip, start: Double, end: Double)] = []
                    for (ci, c) in p.clips.enumerated() {
                        let cs = starts[ci], ce = cs + c.duration
                        if ce > t0 + 1e-4 && cs < max(t0 + 1e-3, t1) - 1e-4 { overlapping.append((c, cs, ce)) }
                    }
                    if overlapping.isEmpty, let loc = p.locate(t0) {
                        let c = p.clips[loc.index]
                        overlapping.append((c, starts[loc.index], starts[loc.index] + c.duration))
                    }
                    guard !overlapping.isEmpty else { rejected.append("motion: no clip there"); continue }
                    mark(markAsset, markSource)
                    if isReset {
                        for item in overlapping { p.setMotion(EffectControls(), for: item.clip) }
                        applied.append("Reset Effect Controls on \(targetLabel)")
                        continue
                    }
                    let totalSpan = max(0.05, t1 - t0)
                    var parts: [String] = []
                    for (idx, item) in overlapping.enumerated() {
                        var m = p.motion(of: item.clip) ?? EffectControls()
                        let a = max(item.start, t0), b = min(item.end, max(t0 + 0.05, t1))
                        let sa = item.clip.srcIn + (a - item.start), sb = item.clip.srcIn + (b - item.start)
                        let holdBefore = (a - item.start) >= 0.45
                        for sp in activeSpecs {
                            func cl(_ v: Double) -> Double { max(sp.lo, min(sp.hi, v)) }
                            if sp.from != nil || sp.to != nil {
                                let v0 = cl(sp.from ?? m[sp.prop].at(sa)), v1 = cl(sp.to ?? sp.def)
                                if overlapping.count == 1 {
                                    m[sp.prop].setRamp(from: v0, to: v1, t0: sa, t1: sb, ease: ease, holdBefore: holdBefore)
                                } else {
                                    let steps = (ease == "linear" || b - a < 0.15) ? 1 : 5
                                    var k = (m[sp.prop].keys ?? []).filter { $0.t < sa - 1.0 / 120 || $0.t > sb + 1.0 / 120 }
                                    let beforeVal = m[sp.prop].at(sa)
                                    let va = v0 + (v1 - v0) * MotionParam.curve((a - t0) / totalSpan, ease: ease)
                                    if holdBefore, abs(beforeVal - va) > 1e-4 { k.append(Keyframe(t: sa - 1.0 / 60, v: beforeVal)) }
                                    for step in 0...steps {
                                        let u = a + (b - a) * Double(step) / Double(steps)
                                        let val = v0 + (v1 - v0) * MotionParam.curve((u - t0) / totalSpan, ease: ease)
                                        k.append(Keyframe(t: item.clip.srcIn + (u - item.start), v: val))
                                    }
                                    m[sp.prop].keys = k.sorted { $0.t < $1.t }
                                }
                                if idx == 0 { parts.append("\(sp.name) \(sp.fmt(v0))→\(sp.fmt(v1))") }
                            } else if let sv = sp.stat {
                                let v = cl(sv)
                                m[sp.prop] = MotionParam(v)
                                if idx == 0 { parts.append("\(sp.name) \(sp.fmt(v))") }
                            }
                        }
                        let cf = applyCropFlip(&m)
                        if idx == 0 { parts += cf }
                        p.setMotion(m, for: item.clip)
                    }
                    let hasAnim = activeSpecs.contains { $0.from != nil || $0.to != nil }
                    applied.append("Motion on \(targetLabel): " + parts.joined(separator: ", ") + (hasAnim && ease != "linear" ? " (eased)" : ""))
                }
            case "effect" where o.id == nil && o.index != nil:
                let fx = o.effect ?? o.style ?? "none"
                guard fx == "none" || ClipEffect.names.contains(fx) else { rejected.append("effect: no effect “\(fx)”"); continue }
                guard let i = o.index, i >= 0, i < n else { rejected.append("effect: needs a word"); continue }
                let e = sw.entries[i]
                guard let c = p.clips.first(where: { $0.assetId == e.assetId && e.word.start >= $0.srcIn - 1e-6 && e.word.start < $0.srcOut }) else {
                    rejected.append("effect at word \(i): that moment is cut"); continue
                }
                p.clipFX.removeAll { $0.asset == c.assetId && $0.source >= c.srcIn - 1e-6 && $0.source < c.srcOut }
                if fx != "none" { p.clipFX.append(ClipFX(asset: c.assetId, source: (c.srcIn + c.srcOut) / 2, effect: fx)) }
                mark(e.assetId, e.word.start)
                applied.append(fx == "none" ? "Clip at word \(i) as shot again" : "Clip at word \(i): \(ClipEffect.labels[fx] ?? fx)")
            case "effect":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.overlays.count else { rejected.append("effect \(o.id ?? "?"): no such B-roll shot"); continue }
                let fx = o.effect ?? o.style ?? "none"
                guard fx == "none" || ClipEffect.names.contains(fx) else { rejected.append("effect: no effect “\(fx)”"); continue }
                p.overlays[k - 1].effect = fx == "none" ? nil : fx
                mark(p.overlays[k - 1].anchorAsset, p.overlays[k - 1].anchorSource)
                applied.append(fx == "none" ? "B-roll b\(k) as shot again" : "B-roll b\(k): \(fx)")
            case "transition":
                guard let i = o.index, i >= 0, i < n else { rejected.append("transition: needs a word"); continue }
                let kind = o.style ?? o.kind ?? "whip"
                guard Transition.kinds.contains(kind) else { rejected.append("transition: no kind “\(kind)” (whip, glitch, flash, dip)"); continue }
                let e = sw.entries[i]
                guard p.timelineTime(asset: e.assetId, source: e.word.start) != nil else { rejected.append("transition at word \(i): that moment is cut"); continue }
                p.transitions.append(Transition(kind: kind, assetId: e.assetId, source: e.word.start, duration: max(0.1, min(1.2, o.seconds ?? 0.3))))
                mark(e.assetId, e.word.start)
                applied.append("\(kind.capitalized) transition at “\(e.word.text)” (word \(i))")
            case "remove_transition":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.transitions.count else { rejected.append("remove_transition \(o.id ?? "?"): no such transition"); continue }
                p.transitions.remove(at: k - 1)
                applied.append("Removed transition t\(k)")
            case "stock":
                rejected.append("stock “\(o.query ?? "")”: the footage wasn't downloaded (\(Stock.apiKey == nil ? "no Pexels API key — add one in Settings" : "download failed"))")
            case "remove_broll":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.overlays.count else { rejected.append("remove_broll \(o.id ?? "?"): no such shot"); continue }
                let ov = p.overlays[k - 1]
                ProjectEditor.removeOverlay(&p, id: ov.id)
                mark(ov.anchorAsset, ov.anchorSource)
                applied.append("Took off B-roll b\(k) (\(p.asset(ov.assetId)?.fileName ?? "clip"))")
            case "dissolve", "audio_lead":
                guard let i = o.index, i >= 0, i < n, let s = o.seconds else { rejected.append("\(o.op): needs a word and seconds"); continue }
                let e = sw.entries[i]
                let mid = (e.word.start + e.word.end) / 2
                guard let ci = p.clips.firstIndex(where: { $0.assetId == e.assetId && mid >= $0.srcIn && mid < $0.srcOut }), ci > 0 else {
                    rejected.append("\(o.op) at word \(i): no cut there"); continue
                }
                if o.op == "dissolve" { ProjectEditor.setCutStyle(&p, at: ci, dissolve: s) } else { ProjectEditor.setCutStyle(&p, at: ci, audioLead: s) }
                mark(e.assetId, p.clips[ci].srcIn)
                applied.append(o.op == "dissolve"
                    ? (s > 0 ? String(format: "%.1fs dissolve at the cut before “%@”", s, e.word.text) : "Straight cut again before “\(e.word.text)”")
                    : (s > 0 ? String(format: "J-cut: sound %.1fs early before “%@”", s, e.word.text)
                             : s < 0 ? String(format: "L-cut: sound runs %.1fs on before “%@”", -s, e.word.text) : "Sound cuts with the picture again before “\(e.word.text)”"))
            case "marker":
                guard let i = o.index, i >= 0, i < n else { rejected.append("marker: not in the footage"); continue }
                let e = sw.entries[i]
                ProjectEditor.addMarker(&p, asset: e.assetId, source: e.word.start, note: o.note ?? "marker")
                applied.append("Marker at “\(e.word.text)”: \(o.note ?? "marker")")
            case "remove_marker":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.markers.count else { rejected.append("remove_marker \(o.id ?? "?"): no such marker"); continue }
                p.markers.remove(at: k - 1)
                applied.append("Removed marker m\(k)")
            case "graphic":
                guard let brief = o.brief, !brief.isEmpty else { rejected.append("graphic: needs a brief"); continue }
                let r = range(o) ?? o.index.flatMap { i in i >= 0 && i < n ? i...i : nil }
                guard let r else { rejected.append("graphic: needs a place (words or index)"); continue }
                let first = sw.entries[r.lowerBound], last = sw.entries[r.upperBound]
                guard let t0 = p.timelineTime(asset: first.assetId, source: first.word.start) else {
                    rejected.append("graphic at word \(r.lowerBound): that moment is cut"); continue
                }
                var len = o.seconds ?? 4
                if o.seconds == nil, r.count > 1, let t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) {
                    len = max(1.5, t1 - t0 + 1.2)   // the last thing to land holds about a second before it leaves
                }
                len = max(0.5, min(60, len, p.duration - t0))
                let label = o.label.flatMap { $0.isEmpty ? nil : $0 } ?? String(brief.prefix(40))
                var g = Graphic(label: label, brief: brief, anchorAsset: first.assetId, anchorSource: first.word.start, duration: len)
                if let f = o.files, !f.isEmpty { g.files = f }
                if o.layout == "card" { g.layout = "card" }
                p.graphics.append(g)
                jobs.append(g.id)
                mark(first.assetId, first.word.start)
                applied.append(String(format: "Designing graphic g%d “%@” at word %d (%.1fs)", p.graphics.count, label, r.lowerBound, len))
            case "resize_graphic":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.graphics.count else {
                    rejected.append("resize_graphic \(o.id ?? "?"): no such graphic"); continue
                }
                let g = p.graphics[k - 1]
                var newLen: Double?
                if let s = o.seconds { newLen = s }
                else if let d = o.delta { newLen = g.duration + d }
                else if let toIdx = o.to, toIdx >= 0, toIdx < n,
                        let startT = p.timelineTime(asset: g.anchorAsset, source: g.anchorSource),
                        let endT = p.wordEnd(asset: sw.entries[toIdx].assetId, start: sw.entries[toIdx].word.start, end: sw.entries[toIdx].word.end) {
                    newLen = endT - startT + 0.4
                }
                guard let raw = newLen else { rejected.append("resize_graphic \(id): needs seconds, delta or end word"); continue }
                let clamped = max(0.3, min(g.captions ? 3600 : 120, raw))
                p.graphics[k - 1].duration = clamped
                mark(g.anchorAsset, g.anchorSource)
                applied.append(String(format: "Graphic g%d “%@” is now %.1fs long%@", k, g.label, clamped, clamped > g.duration ? " (holds before its exit)" : ""))
            case "nudge_graphic":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.graphics.count else {
                    rejected.append("nudge_graphic \(o.id ?? "?"): no such graphic"); continue
                }
                let g = p.graphics[k - 1]
                mark(g.anchorAsset, g.anchorSource)
                if o.reset == true {
                    p.graphics[k - 1].nudge = nil
                    applied.append("Reset position/size of g\(k) “\(g.label)”")
                    continue
                }
                guard o.x != nil || o.y != nil || o.scale != nil else { rejected.append("nudge_graphic \(id): needs x, y, scale or reset"); continue }
                var nu = g.nudge ?? Graphic.Nudge()
                if let x = o.x { nu.x = max(-0.5, min(0.5, x)) }
                if let y = o.y { nu.y = max(-0.5, min(0.5, y)) }
                if let s = o.scale { nu.scale = max(0.3, min(2.5, s)) }
                p.graphics[k - 1].nudge = nu.isIdentity ? nil : nu
                applied.append(String(format: "Nudged g%d “%@” (scale %.2f, x %+.2f, y %+.2f)", k, g.label, nu.scale, nu.x, nu.y))
            case "revise_graphic", "move_graphic", "remove_graphic":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.graphics.count else { rejected.append("\(o.op) \(o.id ?? "?"): no such graphic"); continue }
                let g = p.graphics[k - 1]
                mark(g.anchorAsset, g.anchorSource)
                if o.op == "remove_graphic" {
                    p.graphics.remove(at: k - 1)
                    jobs.removeAll { $0 == g.id }
                    applied.append("Removed graphic g\(k) “\(g.label)”"); continue
                }
                if o.op == "move_graphic" {
                    guard let i = o.index, i >= 0, i < n else { rejected.append("move_graphic: needs a word"); continue }
                    let e = sw.entries[i]
                    guard p.timelineTime(asset: e.assetId, source: e.word.start) != nil else { rejected.append("move_graphic: word \(i) is cut"); continue }
                    p.graphics[k - 1].anchorAsset = e.assetId; p.graphics[k - 1].anchorSource = e.word.start
                    applied.append("Moved g\(k) “\(g.label)” to word \(i)"); continue
                }
                var change = o.brief ?? ""
                if let s = o.seconds, abs(s - g.duration) > 0.05 {
                    p.graphics[k - 1].duration = max(0.5, min(60, s))
                    change += (change.isEmpty ? "" : " ") + String(format: "Make it %.1f seconds long (retime the animation to fit).", s)
                }
                guard !change.isEmpty else { rejected.append("revise_graphic g\(k): no change given"); continue }
                // Several changes before it runs are made together.
                p.graphics[k - 1].pending = [g.pending, change].compactMap { $0 }.joined(separator: " Also: ")
                p.graphics[k - 1].status = .queued
                if !jobs.contains(g.id) { jobs.append(g.id) }
                applied.append("Changing g\(k) “\(g.label)”: \(change.prefix(80))")
            case "captions":
                let r = range(o) ?? (n > 0 ? 0...(n - 1) : nil)
                guard let r else { rejected.append("captions: no words"); continue }
                // First and last words that are in the edit.
                let inEdit = r.filter { p.timelineTime(asset: sw.entries[$0].assetId, source: sw.entries[$0].word.start) != nil }
                guard let fi = inEdit.first, let li = inEdit.last else { rejected.append("captions: those words are all cut"); continue }
                let first = sw.entries[fi], last = sw.entries[li]
                let t0 = p.timelineTime(asset: first.assetId, source: first.word.start)!
                let t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) ?? t0 + 1
                var g = Graphic(label: "Captions", brief: o.brief ?? "Clean, readable captions in the house style.",
                                anchorAsset: first.assetId, anchorSource: first.word.start, duration: min(p.duration - t0, t1 - t0 + 0.4))
                g.captions = true
                p.graphics.append(g)
                jobs.append(g.id)
                mark(first.assetId, first.word.start)
                applied.append(String(format: "Designing captions g%d for words %d–%d (%.1fs)", p.graphics.count, fi, li, g.duration))
            case "music", "sfx":
                if o.op == "sfx", o.clip == nil, let want = o.kind {
                    // From the library: a real recording of that kind, not one already in the edit.
                    let used = Set(p.sounds.map(\.path))
                    guard let e = SoundLibrary.cached().pick(want, avoiding: used) else { rejected.append("sfx: no \(want) in the library"); continue }
                    if !p.soundFiles.contains(where: { $0.path == e.path }) { p.soundFiles.append(SoundFile(path: e.path, duration: e.duration)) }
                    o.clip = (p.soundFiles.firstIndex { $0.path == e.path } ?? 0) + 1
                }
                guard let k = o.clip, k >= 1, k <= p.soundFiles.count else { rejected.append("\(o.op): needs a sound file number"); continue }
                let f = p.soundFiles[k - 1]
                let kind: SoundClip.Kind = o.op == "music" ? .music : .sfx
                let r = range(o) ?? o.index.flatMap { i in i >= 0 && i < n ? i...i : nil } ?? (kind == .music && n > 0 ? 0...(n - 1) : nil)
                guard let r, let wi = r.first(where: { p.timelineTime(asset: sw.entries[$0].assetId, source: sw.entries[$0].word.start) != nil }) else {
                    rejected.append("\(o.op): needs a place in the edit"); continue
                }
                let first = sw.entries[wi], last = sw.entries[r.upperBound]
                let t0 = p.timelineTime(asset: first.assetId, source: first.word.start)!
                // Music starts a beat before its first word; it runs to the last word (or the end of the edit).
                let lead = kind == .music && wi > 0 ? 0.5 : 0
                var anchor = (first.assetId, first.word.start)
                if lead > 0, let loc = p.locate(max(0, t0 - lead)) { anchor = (p.clips[loc.index].assetId, loc.source) }
                let start = p.timelineTime(asset: anchor.0, source: anchor.1) ?? t0
                var len = f.duration
                if kind == .music {
                    let endT = r.upperBound >= n - 1 ? p.duration : (p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) ?? p.duration) + 1.5
                    len = min(f.duration, max(1, endT - start))
                }
                var s = SoundClip(kind: kind, path: f.path, duration: min(len, p.duration - start), anchorAsset: anchor.0, anchorSource: anchor.1)
                if let d = o.db { s.gainDb = max(-40, min(12, d)) }
                if let d = o.duck { s.duckDb = max(0, min(40, d)) }
                p.sounds.append(s)
                mark(first.assetId, first.word.start)
                applied.append(String(format: "%@ %@ from word %d (%.1fs%@)", kind == .music ? "Music" : "Sound effect", f.name, wi, s.duration,
                                      kind == .music && f.duration < p.duration - start - 0.5 ? ", the song is shorter than the edit" : ""))
            case "sound_level", "remove_sound":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.sounds.count else { rejected.append("\(o.op) \(o.id ?? "?"): no such sound"); continue }
                mark(p.sounds[k - 1].anchorAsset, p.sounds[k - 1].anchorSource)
                if o.op == "remove_sound" { applied.append("Removed s\(k) \(p.sounds[k - 1].name)"); p.sounds.remove(at: k - 1); continue }
                if let d = o.db { p.sounds[k - 1].gainDb = max(-40, min(12, d)) }
                if let d = o.duck { p.sounds[k - 1].duckDb = max(0, min(40, d)) }
                applied.append(String(format: "s%d %@: %+.0f dB, dips %.0f dB under speech", k, p.sounds[k - 1].name, p.sounds[k - 1].gainDb, p.sounds[k - 1].duckDb))
            case "move_sound":
                guard let id = o.id, let k = Int(id.dropFirst()), k >= 1, k <= p.sounds.count else { rejected.append("move_sound \(o.id ?? "?"): no such sound"); continue }
                var s = p.sounds[k - 1]
                var notes: [String] = []
                if let i = o.index {
                    guard i >= 0, i < n else { rejected.append("move_sound \(id): word \(i) not in footage"); continue }
                    let e = sw.entries[i]
                    guard p.timelineTime(asset: e.assetId, source: e.word.start) != nil else { rejected.append("move_sound \(id): word \(i) is cut"); continue }
                    s.anchorAsset = e.assetId; s.anchorSource = e.word.start
                    notes.append("moved to word \(i)")
                }
                if let secs = o.seconds {
                    s.duration = max(0.1, secs)
                    notes.append(String(format: "%.1fs long", s.duration))
                } else if let d = o.delta {
                    s.duration = max(0.1, s.duration + d)
                    notes.append(String(format: "%.1fs long", s.duration))
                }
                guard !notes.isEmpty else { rejected.append("move_sound \(id): needs index or seconds"); continue }
                p.sounds[k - 1] = s
                mark(s.anchorAsset, s.anchorSource)
                applied.append("Sound s\(k) \(s.name): " + notes.joined(separator: ", "))
            case "punch_ins":
                let z = o.zoom ?? 1.15
                if z <= 1.001 {
                    applied.append("Removed \(p.punches.count) punch-ins"); p.punches = []
                } else {
                    let motion = Punches.Motion(rawValue: o.style ?? "") ?? .smooth
                    p.punches = Punches.plan(p, an, every: max(0.8, o.seconds ?? 3), zoom: min(1.6, z), motion: motion)
                    applied.append(String(format: "%d punch-ins about every %.1fs (%.0f%%)", p.punches.count, max(0.8, o.seconds ?? 3), (min(1.6, z) - 1) * 100))
                }
            case "subtitles":
                var st = p.subtitles ?? Subtitles()
                if let z = o.size { st.size = max(0.025, min(0.09, z)) }
                if let c = o.caps { st.caps = c }
                if let n = o.chars { st.maxChars = max(8, min(80, n)) }
                p.subtitles = st
                applied.append(String(format: "Plain subtitles for the whole edit (text %.1f%% of the frame height)", st.size * 100))
            case "remove_subtitles":
                p.subtitles = nil
                applied.append("Subtitles off")
            case "fix_word":
                guard let w = o.word?.trimmingCharacters(in: .whitespaces), !w.isEmpty, let to = o.fix?.trimmingCharacters(in: .whitespaces), !to.isEmpty else {
                    rejected.append("fix_word: needs word and fix"); continue
                }
                p.wordFixes[w] = to
                applied.append("“\(w)” is spelled “\(to)” in the subtitles and the .srt")
            case "grade":
                var g = p.grade
                if let l = o.look {
                    guard let base = ColorGrade.look(l) else { rejected.append("grade: unknown look \(l)"); continue }
                    let cams = g.cameras, lut = g.lut
                    g = base; g.cameras = cams; g.lut = lut
                }
                if let x = o.exposure { g.exposure = max(-2, min(2, g.exposure + x)) }
                // Contrast is a multiplier (1 = as shot); a small number like 0.1 means "a bit more", not "flatten it".
                if let x = o.contrast { g.contrast = max(0.5, min(1.6, abs(x) < 0.4 ? g.contrast + x : x)) }
                if let x = o.saturation { g.saturation = max(0, min(2, x)) }
                if let x = o.warmth { g.warmth = max(-3, min(3, g.warmth + x)) }
                if let x = o.tint { g.tint = max(-3, min(3, g.tint + x)) }
                if let x = o.vignette { g.vignette = max(0, min(1, x)) }
                if let x = o.lut {
                    if x.isEmpty || x == "none" { g.lut = nil }
                    else if FileManager.default.fileExists(atPath: x), LUT.load(x) != nil { g.lut = x }
                    else { rejected.append("grade: can't read the LUT \(x)") }
                }
                if let x = o.lut_amount { g.lutAmount = max(0, min(1, x)) }
                if o.clear_camera_match == true { g.cameras = [:] }
                p.grade = g
                applied.append(g.isActive ? String(format: "Grade: exposure %+.2f, contrast %.2f, saturation %.2f, warmth %+.1f%@%@",
                                                   g.exposure, g.contrast, g.saturation, g.warmth, g.vignette > 0 ? String(format: ", vignette %.1f", g.vignette) : "",
                                                   g.lut.map { ", LUT " + ($0 as NSString).lastPathComponent } ?? "")
                                          : "Grade removed")
            case "match_cameras":
                matchCameras = true
                applied.append("Matching the camera angles' colour")
            case "match_reference":
                guard let r = p.reference else { rejected.append("match_reference: no reference video"); continue }
                applied += StyleMatch.apply(r, to: &p, an)
            case "loudness":
                let v = o.lufs ?? -14
                p.mix.loudness = v == 0 ? nil : max(-31, min(-8, v))
                applied.append(p.mix.loudness.map { String(format: "Export loudness %.0f LUFS", $0) } ?? "Export loudness pass off")
            case "brand":
                if let f = o.font { p.brand.font = f }
                if let c = o.colors { p.brand.colors = c }
                if let s = o.style { p.brand.style = s }
                applied.append("House style: \(p.brand.summary)")
            case "add_text":
                guard let text = o.text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else {
                    rejected.append("add_text: needs text"); continue
                }
                let r = range(o) ?? o.index.flatMap { i in i >= 0 && i < n ? i...i : nil }
                guard let r else { rejected.append("add_text: needs words or index"); continue }
                let first = sw.entries[r.lowerBound], last = sw.entries[r.upperBound]
                guard let t0 = p.timelineTime(asset: first.assetId, source: first.word.start) else {
                    rejected.append("add_text at word \(r.lowerBound): that moment is cut"); continue
                }
                var len = o.seconds ?? 3.0
                if o.seconds == nil, r.count > 1, let t1 = p.wordEnd(asset: last.assetId, start: last.word.start, end: last.word.end) {
                    len = max(0.8, t1 - t0 + 0.3)
                }
                len = max(0.3, min(120, len, max(0.3, p.duration - t0)))
                let tx = TextOverlay(text: text, anchorAsset: first.assetId, anchorSource: first.word.start, duration: len,
                                     x: max(-0.5, min(0.5, o.x ?? 0)), y: max(-0.5, min(0.5, o.y ?? 0)),
                                     size: max(0.02, min(0.25, o.size ?? 0.065)),
                                     color: o.color ?? "#FFFFFF", background: o.background,
                                     bold: o.bold ?? true, fade: max(0, min(2, o.fade ?? 0.15)))
                p.titles.append(tx)
                mark(first.assetId, first.word.start)
                applied.append(String(format: "Added text tx%d “%@” at word %d (%.1fs)", p.titles.count, String(text.prefix(40)), r.lowerBound, len))
            case "edit_text", "remove_text":
                guard let id = o.id else { rejected.append("\(o.op): needs id (tx1…)"); continue }
                let digits = id.drop { !$0.isNumber }
                guard let k = Int(digits), k >= 1, k <= p.titles.count else {
                    rejected.append("\(o.op) \(id): no such text overlay"); continue
                }
                if o.op == "remove_text" {
                    let removed = p.titles.remove(at: k - 1)
                    mark(removed.anchorAsset, removed.anchorSource)
                    applied.append("Removed text tx\(k) “\(removed.text.prefix(40))”")
                    continue
                }
                var tx = p.titles[k - 1]
                var notes: [String] = []
                if let t = o.text?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty { tx.text = t; notes.append("text “\(t.prefix(30))”") }
                if let i = o.index {
                    guard i >= 0, i < n else { rejected.append("edit_text \(id): word \(i) not in footage"); continue }
                    let e = sw.entries[i]
                    guard p.timelineTime(asset: e.assetId, source: e.word.start) != nil else { rejected.append("edit_text \(id): word \(i) is cut"); continue }
                    tx.anchorAsset = e.assetId; tx.anchorSource = e.word.start; notes.append("moved to word \(i)")
                }
                if let s = o.seconds { tx.duration = max(0.3, min(120, s)); notes.append(String(format: "%.1fs long", tx.duration)) }
                else if let d = o.delta { tx.duration = max(0.3, min(120, tx.duration + d)); notes.append(String(format: "%.1fs long", tx.duration)) }
                if let x = o.x { tx.x = max(-0.5, min(0.5, x)); notes.append(String(format: "x %+.2f", tx.x)) }
                if let y = o.y { tx.y = max(-0.5, min(0.5, y)); notes.append(String(format: "y %+.2f", tx.y)) }
                if let sz = o.size { tx.size = max(0.02, min(0.25, sz)); notes.append(String(format: "size %.1f%%", tx.size * 100)) }
                if let c = o.color { tx.color = c; notes.append("colour \(c)") }
                if let bg = o.background { tx.background = (bg.isEmpty || bg == "none") ? nil : bg; notes.append(tx.background == nil ? "no background" : "background \(bg)") }
                if let b = o.bold { tx.bold = b; notes.append(b ? "bold" : "regular") }
                if let f = o.fade { tx.fade = max(0, min(2, f)); notes.append(String(format: "fade %.2fs", tx.fade)) }
                guard !notes.isEmpty else { rejected.append("edit_text \(id): no change given"); continue }
                p.titles[k - 1] = tx
                mark(tx.anchorAsset, tx.anchorSource)
                applied.append("Text tx\(k): " + notes.joined(separator: ", "))
            case "set_aspect":
                let raw = (o.aspect ?? "").lowercased().trimmingCharacters(in: .whitespaces)
                let parsed: AspectRatio? = switch raw {
                case "source", "original", "native": .source
                case "landscape", "16:9", "widescreen", "youtube": .landscape
                case "vertical", "9:16", "reels", "shorts", "tiktok", "portrait": .vertical
                case "square", "1:1": .square
                default: AspectRatio(rawValue: raw)
                }
                guard let aspect = parsed else { rejected.append("set_aspect \(o.aspect ?? "?"): use source, landscape, vertical or square"); continue }
                p.aspectRatio = aspect
                applied.append("Aspect ratio set to \(aspect.label)")
            case "clip_volume":
                guard let db = o.db else { rejected.append("clip_volume: needs db"); continue }
                let r = range(o) ?? o.index.flatMap { i in i >= 0 && i < n ? i...i : nil }
                guard let r else { rejected.append("clip_volume: needs words or index"); continue }
                var touched = 0
                for idx in r {
                    let e = sw.entries[idx], mid = (e.word.start + e.word.end) / 2
                    if let c = p.clips.first(where: { $0.assetId == e.assetId && mid >= $0.srcIn - 1e-6 && mid < $0.srcOut }) {
                        p.setGainDb(db, for: c)
                        mark(e.assetId, e.word.start)
                        touched += 1
                    }
                }
                guard touched > 0 else { rejected.append("clip_volume: those words are cut"); continue }
                applied.append(String(format: "Clip volume %+.1f dB on words %d–%d", max(-40, min(18, db)), r.lowerBound, r.upperBound))
            case "mute_track":
                let tr = (o.track_name ?? "").uppercased().trimmingCharacters(in: .whitespaces)
                let valid = Set(["V1", "V2", "V3", "V4", "V5", "G", "A1", "A2"])
                guard valid.contains(tr) else { rejected.append("mute_track \(o.track_name ?? "?"): use V1–V5, G, A1 or A2"); continue }
                let on = o.muted ?? !p.mutedTracks.contains(tr)
                if on { p.mutedTracks.insert(tr) } else { p.mutedTracks.remove(tr) }
                applied.append("\(on ? "Muted" : "Unmuted") track \(tr)")
            case "set_gap":
                guard let i = o.index, i >= 0, i < n, let secs = o.seconds else {
                    rejected.append("set_gap: needs word index and seconds"); continue
                }
                let e = sw.entries[i], mid = (e.word.start + e.word.end) / 2
                guard let c = p.clips.first(where: { $0.assetId == e.assetId && mid >= $0.srcIn - 1e-6 && mid < $0.srcOut }) else {
                    rejected.append("set_gap at word \(i): that moment is cut"); continue
                }
                let clamped = max(0, min(60, secs))
                p.setGap(clamped, before: c)
                mark(e.assetId, e.word.start)
                applied.append(clamped > 0.01 ? String(format: "%.1fs gap before “%@” (word %d)", clamped, e.word.text, i)
                                              : "Closed gap before “\(e.word.text)” (word \(i))")
            case "undo":
                undo = true
            default:
                rejected.append("\(o.op): not something I can do")
            }
        }
        var outcome = Outcome(project: p, applied: applied, rejected: rejected, seekWord: seek, undo: undo,
                              previewAt: firstAt?.1, previewAsset: firstAt?.0)
        outcome.graphicJobs = jobs.filter { id in p.graphics.contains { $0.id == id } }
        outcome.matchCameras = matchCameras
        return outcome
    }

    /// True if a change would take out more than half of what's left: too big to apply without a look first.
    public static func isDrastic(before: Project, after: Project) -> Bool {
        before.duration > 5 && after.duration < before.duration * 0.5
    }

    // MARK: Chat log on disk (shared by the app and the CLI)

    public static func loadHistory(projectDir: String) -> [Turn] {
        let path = (projectDir as NSString).appendingPathComponent("chat.json")
        let dec = JSONDecoder(); dec.dateDecodingStrategy = .iso8601
        guard let d = FileManager.default.contents(atPath: path), let h = try? dec.decode([Turn].self, from: d) else { return [] }
        return h
    }

    public static func saveHistory(_ h: [Turn], projectDir: String) {
        let path = (projectDir as NSString).appendingPathComponent("chat.json")
        let enc = JSONEncoder(); enc.outputFormatting = [.prettyPrinted]; enc.dateEncodingStrategy = .iso8601
        try? enc.encode(h).write(to: URL(fileURLWithPath: path))
    }
}
