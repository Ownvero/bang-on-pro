import CutEngine
import Foundation

/// What Effect Controls is showing: a graphic on G, a B-roll shot on V2–V5, or a story clip on V1.
enum ControlTarget: Equatable {
    case clip(Clip, start: Double)
    case overlay(Overlay, start: Double)
    case graphic(Graphic, start: Double)

    var title: String {
        switch self {
        case .clip: return "V1"
        case .overlay(let o, _): return "V\(o.videoTrack)"
        case .graphic: return "G"
        }
    }
    /// Timeline start, the clip's first source second and its length.
    var span: (start: Double, srcIn: Double, length: Double) {
        switch self {
        case .clip(let c, let s): return (s, c.srcIn, c.duration)
        case .overlay(let o, let s): return (s, o.srcIn, o.duration)
        case .graphic(let g, let s): return (s, 0, g.duration)
        }
    }
}

extension EditorStore {
    /// The selected graphic, else the selected B-roll shot, else the selected story clip, else the story clip under
    /// the playhead (as Premiere shows the clip you clicked).
    var controlTarget: ControlTarget? {
        guard let p = project else { return nil }
        if let id = selectedGraphicID, let (g, s) = p.placedGraphics.first(where: { $0.graphic.id == id }) { return .graphic(g, start: s) }
        if let id = selectedOverlayID, let (o, s) = p.placedOverlays.first(where: { $0.overlay.id == id }) { return .overlay(o, start: s) }
        let starts = clipStarts
        if let id = selectedClipID, let i = p.clips.firstIndex(where: { $0.id == id }), i < starts.count { return .clip(p.clips[i], start: starts[i]) }
        if let loc = p.clipAt(currentTime) ?? p.locate(currentTime), loc.index < starts.count { return .clip(p.clips[loc.index], start: starts[loc.index]) }
        return nil
    }

    var controls: EffectControls {
        guard let p = project, let t = controlTarget else { return EffectControls() }
        switch t {
        case .clip(let c, _): return p.motion(of: c) ?? EffectControls()
        case .overlay(let o, _): return o.motion ?? EffectControls()
        case .graphic(let g, _): return g.motion ?? EffectControls()
        }
    }

    /// The playhead in the target clip's own source seconds (where keyframes live).
    var controlTime: Double {
        guard let sp = controlTarget?.span else { return 0 }
        return sp.srcIn + max(0, min(sp.length, currentTime - sp.start))
    }

    func timelineTime(ofControlTime src: Double) -> Double? {
        guard let sp = controlTarget?.span else { return nil }
        return sp.start + (src - sp.srcIn)
    }

    /// Starts one undo step for a run of control changes (a drag on a value).
    func beginControlsEdit() { checkpoint() }

    /// Changes the target's controls. While dragging (`live`), the preview is rebuilt at most every 0.12 s and
    /// nothing is saved until `endControlsEdit`.
    func editControls(live: Bool = false, _ f: (inout EffectControls, Double) -> Void) {
        guard var p = project, let target = controlTarget else { return }
        if !live { checkpoint() }
        var m = controls
        f(&m, controlTime)
        switch target {
        case .clip(let c, _): p.setMotion(m, for: c)
        case .overlay(let o, _):
            if let i = p.overlays.firstIndex(where: { $0.id == o.id }) { p.overlays[i].motion = m.isIdentity ? nil : m }
        case .graphic(let g, _):
            if let i = p.graphics.firstIndex(where: { $0.id == g.id }) { p.graphics[i].motion = m.isIdentity ? nil : m }
        }
        project = p
        if case .graphic(let g, _) = target, liveGraphicIDs.contains(g.id) {
            if !live { save(); status = "Effect Controls changed. ⌘Z to undo." }
            return
        }
        if live { scheduleControlsRebuild() } else { afterEdit("Effect Controls changed. ⌘Z to undo.") }
    }

    func endControlsEdit() { afterEdit("Effect Controls changed. ⌘Z to undo.") }

    private func scheduleControlsRebuild() {
        controlsRebuild?.cancel()
        controlsRebuild = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 120_000_000)
            guard !Task.isCancelled, let self else { return }
            await self.rebuildPlayer()
        }
    }

    func resetControls(_ props: [EffectControls.Property]) {
        editControls { m, _ in for p in props { m[p] = EffectControls()[p] } }
    }

    /// Jumps the playhead to the previous or next keyframe of a property.
    func goToKey(_ prop: EffectControls.Property, next: Bool) {
        let m = controls[prop], t = controlTime
        guard let k = next ? m.nextKey(after: t) : m.previousKey(before: t), let tl = timelineTime(ofControlTime: k) else { return }
        seek(tl)
    }

    /// Moves all keyframes at `oldT` (in clip source seconds) to `newT`.
    func moveKeys(from oldT: Double, to newT: Double) {
        guard abs(newT - oldT) > 1.0 / 240 else { return }
        editControls { m, _ in m.moveKeys(from: oldT, to: newT) }
    }

    /// Deletes all keyframes at `t` (in clip source seconds).
    func removeKeys(at t: Double) {
        editControls { m, _ in m.removeKeys(at: t) }
    }

    /// Sets the outgoing easing curve on a keyframe at the playhead.
    func setKeyEase(_ prop: EffectControls.Property, extra: EffectControls.Property? = nil, _ ease: String) {
        editControls { m, t in
            m[prop].setEase(ease, at: t)
            if let extra { m[extra].setEase(ease, at: t) }
        }
    }

    /// Sets dialogue gain (dB) on the currently targeted V1 clip.
    func setTargetClipGain(_ db: Double, live: Bool = false) {
        guard var p = project, case .clip(let c, _) = controlTarget else { return }
        if !live { checkpoint() }
        p.setGainDb(db, for: c)
        project = p
        if live { scheduleControlsRebuild() } else { afterEdit(String(format: "Clip volume %+.1f dB. ⌘Z to undo.", db)) }
    }

    /// Sets audio volume (0…1) on the currently targeted B-roll clip.
    func setTargetOverlayVolume(_ v: Float, live: Bool = false) {
        guard var p = project, case .overlay(let o, _) = controlTarget,
              let i = p.overlays.firstIndex(where: { $0.id == o.id }) else { return }
        if !live { checkpoint() }
        p.overlays[i].volume = max(0, min(1, v))
        project = p
        if live { scheduleControlsRebuild() } else { afterEdit(String(format: "B-roll volume %.0f%%. ⌘Z to undo.", p.overlays[i].volume * 100)) }
    }

    /// Moves a B-roll shot to another video track (V2, V3 …).
    func setTrack(_ id: String, _ track: Int) {
        guard let p = project, let i = p.overlays.firstIndex(where: { $0.id == id }), p.overlays[i].videoTrack != track else { return }
        change("Moved to V\(track). ⌘Z to undo.") { q, _ in q.overlays[i].track = max(2, track) }
    }

    /// Moves a B-roll shot in time and, when given, to another track, as one step.
    func moveOverlay(_ id: String, to t: Double, track: Int?) {
        guard let p = project, let loc = p.locate(max(0, min(p.duration - 0.05, t))) else { return }
        let c = p.clips[loc.index]
        change("Moved B-roll\(track.map { " to V\($0)" } ?? ""). ⌘Z to undo.") { q, _ in
            ProjectEditor.moveOverlay(&q, id: id, anchorAsset: c.assetId, anchorSource: loc.source)
            if let track, let i = q.overlays.firstIndex(where: { $0.id == id }) { q.overlays[i].track = max(2, track) }
        }
    }
}
