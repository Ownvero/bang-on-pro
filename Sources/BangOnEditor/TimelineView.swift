import AppKit
import CutEngine
import SwiftUI

/// Premiere Pro–style timeline: vertical tool strip, pinned track header rail (G, V2–V5, V1, A1, A2) with
/// visibility/mute toggles, magnetic dual-edge snapping with vertical snap guides, live hover trim brackets,
/// snapped razor guide, floating timecode/delta HUD tooltips, and trackpad pinch-to-zoom.
struct TimelineView: View {
    @ObservedObject var store: EditorStore
    @State private var drag: DragMode?

    enum DragMode {
        case scrub
        case trim(clipID: String, left: Bool, startX: CGFloat, origDuration: Double, origEdge: Double)
        case overlay(id: String, start: Double, duration: Double, startX: CGFloat, lane: Lane)
        case move(clipID: String, startX: CGFloat, origStart: Double, origDuration: Double, origGap: Double, clipIndex: Int)
        case trimItem(id: String, left: Bool, startX: CGFloat, origStart: Double, origDuration: Double)
        case razor
    }
    enum Lane { case broll, graphic, title, sound }

    @State private var overlayShift: (id: String, dx: CGFloat)?
    @State private var overlayTrack: (id: String, track: Int)?
    @State private var moveX: (id: String, x: CGFloat, startX: CGFloat)?
    @State private var isSliding = false
    @State private var itemTrim: (id: String, left: Bool, dx: CGFloat)?
    @State private var dropX: CGFloat?
    @State private var hoverPoint: CGPoint?
    @State private var snapGuideTime: Double?
    @State private var hud: (text: String, x: CGFloat, y: CGFloat)?
    @State private var pinchBaseZoom: Double?

    static let ruler: CGFloat = 26
    static let video: CGFloat = 60
    static let audio: CGFloat = 58
    static let gap: CGFloat = 3
    nonisolated(unsafe) static var brollLanes = 2
    static let laneH: CGFloat = 26
    static var broll: CGFloat { CGFloat(brollLanes) * laneH }
    static func laneY(_ track: Int) -> CGFloat { brollTop + CGFloat(brollLanes - (max(2, track) - 1)) * laneH }
    static func track(atY y: CGFloat) -> Int {
        let i = Int(floor((y - brollTop) / laneH))
        return max(2, min(brollLanes + 1, brollLanes + 1 - i))
    }
    static let gfx: CGFloat = 24
    static let sfx: CGFloat = 26
    static var brollTop: CGFloat { ruler + gfx + gap }
    static var videoTop: CGFloat { brollTop + broll + gap }
    static let leftPad: CGFloat = 10
    static var audioTop: CGFloat { videoTop + video + gap }
    static var soundTop: CGFloat { audioTop + audio + gap }
    static var height: CGFloat { soundTop + sfx + 10 }

    // Premiere-inspired dark NLE palette.
    static let bgDark = Color(red: 0.095, green: 0.095, blue: 0.11)
    static let bgRuler = Color(red: 0.125, green: 0.125, blue: 0.14)
    static let bgLaneAlt = Color(red: 0.112, green: 0.112, blue: 0.128)
    static let bgHeader = Color(red: 0.135, green: 0.135, blue: 0.15)
    static let premiereBlue = Color(red: 0.25, green: 0.58, blue: 1.0)

    var body: some View {
        let used = store.project?.overlays.map(\.videoTrack).max() ?? 2
        Self.brollLanes = min(4, max(2, used))
        return HStack(spacing: 0) {
            toolStrip
            Divider()
            trackHeaderRail
            Divider()
            GeometryReader { geo in
                ScrollView(.horizontal, showsIndicators: true) {
                    let width = max(geo.size.width, CGFloat(store.duration * store.zoom) + 220)
                    ZStack(alignment: .topLeading) {
                        Canvas { ctx, size in draw(ctx, size) }
                            .frame(width: width, height: Self.height)
                            .contentShape(Rectangle())
                            .gesture(dragGesture)
                            .gesture(MagnifyGesture()
                                .onChanged { val in
                                    if pinchBaseZoom == nil { pinchBaseZoom = store.zoom }
                                    store.zoom = max(4, min(800, pinchBaseZoom! * Double(val.magnification)))
                                }
                                .onEnded { _ in pinchBaseZoom = nil })
                            .onContinuousHover { phase in
                                switch phase {
                                case .active(let p):
                                    hoverPoint = p
                                    updateCursor(at: p)
                                case .ended:
                                    hoverPoint = nil
                                    NSCursor.arrow.set()
                                }
                            }
                            .dropDestination(for: String.self) { items, loc in
                                dropX = nil
                                guard let item = items.first else { return false }
                                store.drop(item, at: t(loc.x), onBroll: loc.y >= Self.brollTop && loc.y < Self.videoTop)
                                return true
                            } isTargeted: { on in if !on { dropX = nil } }
                            .contextMenu { contextMenuItems }

                        // Premiere-style blue playhead (pentagon shield in ruler + crisp vertical needle).
                        PlayheadView(height: Self.height, rulerHeight: Self.ruler)
                            .offset(x: x(store.currentTime) - 6)
                            .allowsHitTesting(false)

                        // Floating dark HUD pill during scrubbing, dragging, or trimming.
                        if let h = hud {
                            Text(h.text)
                                .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 7).padding(.vertical, 3)
                                .background(RoundedRectangle(cornerRadius: 4).fill(Color.black.opacity(0.88)))
                                .overlay(RoundedRectangle(cornerRadius: 4).stroke(Self.premiereBlue.opacity(0.7), lineWidth: 1))
                                .fixedSize()
                                .position(x: max(56, min(width - 66, h.x)), y: max(14, h.y))
                                .allowsHitTesting(false)
                        }
                    }
                    .frame(width: width, height: Self.height, alignment: .topLeading)
                }
                .background(Self.bgDark)
                .onAppear { store.timelineWidth = geo.size.width }
                .onChange(of: geo.size.width) { _, w in store.timelineWidth = w }
            }
        }
        .frame(height: Self.height + 14)
        .background(Self.bgDark)
    }

    // MARK: - Left Vertical Premiere Tool Strip

    var toolStrip: some View {
        VStack(spacing: 4) {
            toolButton(icon: "cursorarrow", active: store.tool == .select, tip: "Selection Tool (V)") {
                store.tool = .select; store.status = "Selection tool (V)"
            }
            toolButton(icon: "scissors", active: store.tool == .razor, tip: "Razor Tool (C)") {
                store.tool = .razor; store.status = "Razor tool (C): click any clip to cut"
            }
            toolButton(icon: "textformat", active: false, tip: "Add Text Overlay (T)") {
                store.addTextHere()
            }
            Divider().padding(.horizontal, 5).padding(.vertical, 2)
            toolButton(icon: "magnet", active: store.snapping, tip: "Snap in Timeline (S)") {
                store.snapping.toggle(); store.status = store.snapping ? "Snapping on (S)" : "Snapping off (S)"
            }
            toolButton(icon: "arrow.left.and.right.square", active: false, tip: "Zoom to Fit (\\)") {
                store.zoomToFit()
            }
            Spacer()
        }
        .padding(.top, 6)
        .frame(width: 34)
        .frame(maxHeight: .infinity)
        .background(Self.bgHeader)
    }

    func toolButton(icon: String, active: Bool, tip: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(active ? Color.white : Color.secondary)
                .frame(width: 24, height: 24)
                .background(RoundedRectangle(cornerRadius: 4).fill(active ? Self.premiereBlue : Color.clear))
        }
        .buttonStyle(.plain)
        .help(tip)
    }

    // MARK: - Pinned (Non-Scrolling) Track Header Rail

    var trackHeaderRail: some View {
        let muted = store.project?.mutedTracks ?? []
        let brollTracks = Array((2...(Self.brollLanes + 1)).reversed())
        return VStack(spacing: 0) {
            // Top corner above track headers (aligns with ruler).
            HStack {
                Text("TRACKS")
                    .font(.system(size: 8.5, weight: .bold, design: .monospaced))
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity)
            .frame(height: Self.ruler)
            .background(Self.bgRuler)

            // G track (Graphics & Text)
            trackHeaderRow(name: "G", accent: Color(red: 0.56, green: 0.36, blue: 0.90), height: Self.gfx, isAudio: false, muted: muted.contains("G"))
            Spacer().frame(height: Self.gap)

            // V5..V2 (B-roll)
            VStack(spacing: 0) {
                ForEach(brollTracks, id: \.self) { k in
                    trackHeaderRow(name: "V\(k)", accent: Color(red: 0.85, green: 0.52, blue: 0.16), height: Self.laneH, isAudio: false, muted: muted.contains("V\(k)"))
                }
            }
            Spacer().frame(height: Self.gap)

            // V1 (Main Story Video)
            trackHeaderRow(name: "V1", accent: Color(red: 0.28, green: 0.50, blue: 0.88), height: Self.video, isAudio: false, muted: muted.contains("V1"))
            Spacer().frame(height: Self.gap)

            // A1 (Dialogue Audio)
            trackHeaderRow(name: "A1", accent: Color(red: 0.16, green: 0.60, blue: 0.44), height: Self.audio, isAudio: true, muted: muted.contains("A1"))
            Spacer().frame(height: Self.gap)

            // A2 (Music & SFX)
            trackHeaderRow(name: "A2", accent: Color(red: 0.18, green: 0.68, blue: 0.54), height: Self.sfx, isAudio: true, muted: muted.contains("A2"))
            Spacer()
        }
        .frame(width: 74)
        .frame(maxHeight: .infinity)
        .background(Self.bgHeader)
    }

    func trackHeaderRow(name: String, accent: Color, height: CGFloat, isAudio: Bool, muted: Bool) -> some View {
        HStack(spacing: 4) {
            Rectangle().fill(muted ? Color.gray.opacity(0.35) : accent).frame(width: 3)
            Text(name)
                .font(.system(size: 10.5, weight: .bold, design: .monospaced))
                .foregroundStyle(muted ? .secondary : .primary)
                .frame(width: 24, alignment: .leading)
            Spacer(minLength: 0)
            Button { store.toggleTrackMute(name) } label: {
                if isAudio {
                    Text("M")
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(muted ? .white : .secondary)
                        .frame(width: 18, height: 16)
                        .background(RoundedRectangle(cornerRadius: 3).fill(muted ? Color.red.opacity(0.85) : Color.white.opacity(0.07)))
                } else {
                    Image(systemName: muted ? "eye.slash" : "eye")
                        .font(.system(size: 9.5))
                        .foregroundStyle(muted ? .red : .secondary)
                        .frame(width: 18, height: 16)
                        .background(RoundedRectangle(cornerRadius: 3).fill(muted ? Color.red.opacity(0.22) : Color.white.opacity(0.07)))
                }
            }
            .buttonStyle(.plain)
            .help(muted ? "Enable \(name)" : (isAudio ? "Mute \(name)" : "Hide \(name)"))
            .padding(.trailing, 5)
        }
        .frame(height: height)
        .background(Color.white.opacity(0.02))
        .overlay(alignment: .bottom) { Rectangle().fill(Color.black.opacity(0.35)).frame(height: 1) }
    }

    @ViewBuilder
    var contextMenuItems: some View {
        Button("Split at Playhead (⌘K)") { store.splitAtPlayhead() }
        Button("Add Text Overlay Here (T)") { store.addTextHere() }
        Button("Toggle Cross Dissolve at Nearest Cut (⌘D)") { store.toggleDissolve() }
        Toggle("Show Transform Box on Preview", isOn: $store.showTransformBox)
        Divider()
        if let gi = store.selectedGapIndex {
            Button("Ripple Delete Gap (⌫)") { store.closeGap(beforeClipIndex: gi) }
        } else if let oid = store.selectedOverlayID {
            Menu("Move Selected B-roll to Track") {
                ForEach(2...5, id: \.self) { tr in
                    Button("V\(tr)") { store.setTrack(oid, tr) }
                }
            }
            Button("Remove Selected B-roll", role: .destructive) { store.removeSelectedOverlay() }
        } else if store.selectedTitleID != nil {
            Button("Remove Selected Text", role: .destructive) { store.removeSelectedTitle() }
        } else if store.selectedGraphicID != nil {
            Button("Remove Selected Graphic", role: .destructive) { store.removeSelectedGraphic() }
        } else if store.selectedSoundID != nil {
            Button("Remove Selected Sound", role: .destructive) { store.removeSelectedSound() }
        } else if store.selectedClipID != nil {
            Button("Reset Effect Controls") { store.resetControls(EffectControls.Property.allCases) }
            Button("Delete Clip (Leave Gap) (⌫)", role: .destructive) { store.deleteSelectedClip(ripple: false) }
            Button("Ripple Delete Clip (⇧⌫)", role: .destructive) { store.deleteSelectedClip(ripple: true) }
        }
    }

    func x(_ t: Double) -> CGFloat { Self.leftPad + CGFloat(t * store.zoom) }
    func t(_ x: CGFloat) -> Double { max(0, Double(x - Self.leftPad) / store.zoom) }

    func updateCursor(at p: CGPoint) {
        if store.tool == .razor && p.y > Self.ruler {
            NSCursor.crosshair.set()
        } else if hoveredEdge(at: p) != nil {
            NSCursor.resizeLeftRight.set()
        } else if p.y <= Self.ruler {
            NSCursor.openHand.set()
        } else {
            NSCursor.arrow.set()
        }
    }

    // MARK: - Drawing

    func draw(_ ctx: GraphicsContext, _ size: CGSize) {
        let clips = store.clips
        let fps = store.fps
        let muted = store.project?.mutedTracks ?? []
        let gY = Self.ruler
        let vY = Self.videoTop
        let aY = Self.audioTop
        let sY = Self.soundTop

        // Track background wells & crisp lane separators.
        ctx.fill(Path(CGRect(x: 0, y: 0, width: size.width, height: Self.ruler)), with: .color(Self.bgRuler))
        ctx.fill(Path(CGRect(x: 0, y: gY, width: size.width, height: Self.gfx)), with: .color(Self.bgLaneAlt))
        for k in 2...(Self.brollLanes + 1) {
            let ly = Self.laneY(k)
            let isDropTarget = overlayTrack?.track == k
            let fill = isDropTarget ? Self.premiereBlue.opacity(0.14) : (k % 2 == 0 ? Self.bgDark : Self.bgLaneAlt)
            ctx.fill(Path(CGRect(x: 0, y: ly, width: size.width, height: Self.laneH)), with: .color(fill))
            ctx.fill(Path(CGRect(x: 0, y: ly + Self.laneH - 1, width: size.width, height: 1)), with: .color(.white.opacity(0.05)))
        }
        ctx.fill(Path(CGRect(x: 0, y: vY, width: size.width, height: Self.video)), with: .color(Self.bgLaneAlt))
        ctx.fill(Path(CGRect(x: 0, y: aY, width: size.width, height: Self.audio)), with: .color(Self.bgDark))
        ctx.fill(Path(CGRect(x: 0, y: sY, width: size.width, height: Self.sfx)), with: .color(Self.bgLaneAlt))

        // Video / Audio main divider line (Premiere's iconic center horizon).
        ctx.fill(Path(CGRect(x: 0, y: vY + Self.video + 1, width: size.width, height: 1.5)), with: .color(.white.opacity(0.12)))
        ctx.fill(Path(CGRect(x: 0, y: Self.ruler - 1, width: size.width, height: 1)), with: .color(.white.opacity(0.10)))

        // Ruler ticks & faint vertical gridlines across tracks.
        let steps: [Double] = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300]
        let major = steps.first { $0 * store.zoom >= 86 } ?? 600
        let minor = major / 4
        var tick = 0.0
        while x(tick) < size.width {
            let px = x(tick)
            ctx.stroke(Path { $0.move(to: CGPoint(x: px, y: 14)); $0.addLine(to: CGPoint(x: px, y: Self.ruler)) },
                       with: .color(.white.opacity(0.28)), lineWidth: 1)
            ctx.stroke(Path { $0.move(to: CGPoint(x: px, y: Self.ruler)); $0.addLine(to: CGPoint(x: px, y: size.height)) },
                       with: .color(.white.opacity(0.03)), lineWidth: 1)
            ctx.draw(Text(formatTime(tick, fps: fps)).font(.system(size: 9, design: .monospaced)).foregroundColor(.white.opacity(0.55)),
                     at: CGPoint(x: px + 4, y: 7), anchor: .leading)
            for m in 1..<4 {
                let mx = x(tick + minor * Double(m))
                if mx < size.width {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: mx, y: 20)); $0.addLine(to: CGPoint(x: mx, y: Self.ruler)) },
                               with: .color(.white.opacity(0.14)), lineWidth: 1)
                }
            }
            tick += major
        }

        // In and Out marks shaded across every track.
        if let a = store.markIn ?? (store.markOut != nil ? 0 : nil) {
            let b = store.markOut ?? store.duration
            let r = CGRect(x: x(a), y: 0, width: max(1, x(b) - x(a)), height: size.height)
            ctx.fill(Path(r), with: .color(.white.opacity(0.07)))
            ctx.fill(Path(CGRect(x: r.minX, y: 0, width: r.width, height: Self.ruler)), with: .color(Self.premiereBlue.opacity(0.28)))
            if store.markIn != nil { ctx.draw(Text("I").font(.system(size: 9, weight: .bold)).foregroundColor(.white), at: CGPoint(x: r.minX + 3, y: 19), anchor: .leading) }
            if store.markOut != nil { ctx.draw(Text("O").font(.system(size: 9, weight: .bold)).foregroundColor(.white), at: CGPoint(x: r.maxX - 3, y: 19), anchor: .trailing) }
        }

        // V1 + A1 story clips (and selectable empty gaps between clips).
        var start = 0.0
        for (i, c) in clips.enumerated() {
            if c.gap > 0.01 {
                let gx0 = x(start), gx1 = x(start + c.gap)
                let gRect = CGRect(x: gx0, y: vY + 1, width: max(2, gx1 - gx0 - 1), height: Self.video + Self.gap + Self.audio - 2)
                let gapSelected = store.selectedGapIndex == i
                let gapHovered = hoverPoint.map { gRect.contains($0) } ?? false
                if gapSelected {
                    ctx.fill(Path(roundedRect: gRect, cornerRadius: 2), with: .color(Self.premiereBlue.opacity(0.22)))
                    ctx.stroke(Path(roundedRect: gRect.insetBy(dx: 0.5, dy: 0.5), cornerRadius: 2), with: .color(.white.opacity(0.85)), lineWidth: 1.5)
                } else if gapHovered {
                    ctx.fill(Path(roundedRect: gRect, cornerRadius: 2), with: .color(.white.opacity(0.05)))
                }
                if gRect.width > 44 {
                    ctx.draw(Text(String(format: "%.1fs", c.gap)).font(.system(size: 9, design: .monospaced)).foregroundColor(.white.opacity(gapSelected ? 0.9 : 0.3)),
                             at: CGPoint(x: gRect.midX, y: vY + Self.video / 2))
                }
                start += c.gap
            }
            let analysis = store.analyses[c.assetId]
            let x0 = x(start), x1 = x(start + c.duration)
            let w = max(2, x1 - x0 - 1)
            let selected = c.id == store.selectedClipID
            let vRect = CGRect(x: x0, y: vY + 1, width: w, height: Self.video - 2)
            let aRect = CGRect(x: x0, y: aY + 1, width: w, height: Self.audio - 2)
            let hovered = hoverPoint.map { vRect.contains($0) || aRect.contains($0) } ?? false

            let angleNo = store.project?.group(of: c.assetId)?.number(c.videoAsset)
            let palette: [(Double, Double, Double)] = [(0.21, 0.38, 0.72), (0.48, 0.28, 0.68), (0.14, 0.48, 0.56), (0.64, 0.38, 0.16)]
            let base = palette[((angleNo ?? 1) - 1) % palette.count]
            let lift = selected ? 0.14 : hovered ? 0.05 : 0.0
            let vColor = Color(red: min(1, base.0 + lift), green: min(1, base.1 + lift), blue: min(1, base.2 + lift))
            let aColor = selected ? Color(red: 0.20, green: 0.62, blue: 0.44)
                : hovered ? Color(red: 0.15, green: 0.48, blue: 0.35)
                : Color(red: 0.12, green: 0.41, blue: 0.30)

            // Video clip body + Premiere top header bar + crisp border.
            ctx.fill(Path(roundedRect: vRect, cornerRadius: 3), with: .color(vColor))
            if vRect.height > 18 {
                let head = CGRect(x: vRect.minX, y: vRect.minY, width: vRect.width, height: 17)
                ctx.fill(Path(roundedRect: head, cornerRadius: 3), with: .color(.white.opacity(0.11)))
            }
            ctx.fill(Path(roundedRect: aRect, cornerRadius: 3), with: .color(aColor))

            // Clip label & duration.
            if vRect.width > 36, let a = analysis {
                let words = a.words.filter { let m = ($0.start + $0.end) / 2; return m >= c.srcIn && m < c.srcOut }.prefix(8)
                let said = words.isEmpty ? "Clip \(i + 1)" : words.map(\.text).joined(separator: " ")
                let label = angleNo.map { "Cam \($0) · " + said } ?? said
                var inner = ctx
                inner.clip(to: Path(vRect.insetBy(dx: 5, dy: 0)))
                inner.draw(Text(label).font(.system(size: 10.5, weight: .semibold)).foregroundColor(.white),
                           at: CGPoint(x: x0 + 6, y: vRect.minY + 9), anchor: .leading)
                inner.draw(Text(formatTime(c.duration)).font(.system(size: 9, design: .monospaced)).foregroundColor(.white.opacity(0.68)),
                           at: CGPoint(x: x0 + 6, y: vRect.maxY - 9), anchor: .leading)
            }

            if vRect.width > 24, store.project?.effect(of: c) != nil || store.project?.motion(of: c) != nil {
                let b = CGRect(x: vRect.maxX - 22, y: vRect.minY + 2, width: 18, height: 13)
                ctx.fill(Path(roundedRect: b, cornerRadius: 2.5), with: .color(.black.opacity(0.55)))
                ctx.draw(Text("fx").font(.system(size: 8.5, weight: .bold)).foregroundColor(.yellow), at: CGPoint(x: b.midX, y: b.midY))
            }

            // A1 waveform + horizontal audio gain rubber-band line (Premiere style).
            if let a = analysis, aRect.width > 2 {
                var path = Path()
                let mid = aRect.midY
                let stepPx: CGFloat = 2
                var px = aRect.minX
                while px < aRect.maxX {
                    let s = c.srcIn + Double(px - x0) / store.zoom
                    let e = s + Double(stepPx) / store.zoom
                    let db = AudioAnalysis.peakDb(a.envelope, TimeSpan(s, max(e, s + a.hop)))
                    let norm = CGFloat(max(0, min(1, (db + 72) / 66)))
                    let h = max(0.5, norm * (Self.audio / 2 - 5))
                    path.addRect(CGRect(x: px, y: mid - h, width: stepPx * 0.72, height: h * 2))
                    px += stepPx
                }
                ctx.fill(path, with: .color(.white.opacity(0.70)))
            }
            let gainDb = store.project?.gainDb(of: c) ?? 0
            let gainNorm = CGFloat(max(0.08, min(0.92, 0.5 - gainDb / 48.0)))
            let gainY = aRect.minY + aRect.height * gainNorm
            ctx.stroke(Path { $0.move(to: CGPoint(x: aRect.minX + 1, y: gainY)); $0.addLine(to: CGPoint(x: aRect.maxX - 1, y: gainY)) },
                       with: .color(abs(gainDb) > 0.1 ? .yellow.opacity(0.85) : .white.opacity(0.28)), lineWidth: 1)

            // Crisp Premiere selection / hover outline.
            if selected {
                ctx.stroke(Path(roundedRect: vRect.insetBy(dx: 0.5, dy: 0.5), cornerRadius: 3), with: .color(.white), lineWidth: 1.75)
                ctx.stroke(Path(roundedRect: aRect.insetBy(dx: 0.5, dy: 0.5), cornerRadius: 3), with: .color(.white.opacity(0.9)), lineWidth: 1.5)
            } else if hovered {
                ctx.stroke(Path(roundedRect: vRect.insetBy(dx: 0.5, dy: 0.5), cornerRadius: 3), with: .color(.white.opacity(0.35)), lineWidth: 1)
            }

            if moveX?.id == c.id {
                ctx.fill(Path(roundedRect: vRect, cornerRadius: 3), with: .color(.black.opacity(0.55)))
                ctx.fill(Path(roundedRect: aRect, cornerRadius: 3), with: .color(.black.opacity(0.55)))
            }

            // Cut seam marker (only when touching the previous clip).
            if i > 0 && c.gap < 0.01 {
                if clips[i - 1].assetId != c.assetId {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: x0, y: vY - 2)); $0.addLine(to: CGPoint(x: x0, y: aY + Self.audio)) },
                               with: .color(.orange), lineWidth: 2)
                } else if abs(clips[i - 1].srcOut - c.srcIn) < 1e-6 {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: x0, y: vY)); $0.addLine(to: CGPoint(x: x0, y: vY + Self.video)) },
                               with: .color(.white.opacity(0.85)), lineWidth: 1.2)
                } else {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: x0, y: vY)); $0.addLine(to: CGPoint(x: x0, y: aY + Self.audio)) },
                               with: .color(.black.opacity(0.75)), lineWidth: 1.2)
                }
            }
            start += c.duration
        }

        // V2–V5: B-roll overlays.
        for (o, s) in store.project?.placedOverlays ?? [] {
            let dx = overlayShift?.id == o.id ? overlayShift!.dx : 0
            let tr = overlayTrack?.id == o.id ? overlayTrack!.track : o.videoTrack
            let r = trimmed(CGRect(x: x(s) + dx, y: Self.laneY(tr) + 2, width: max(4, CGFloat(o.duration) * CGFloat(store.zoom) - 1), height: Self.laneH - 4), o.id)
            let sel = o.id == store.selectedOverlayID
            let hov = hoverPoint.map { r.contains($0) } ?? false
            let dim = muted.contains("V\(tr)") ? 0.32 : 1.0
            let col = sel ? Color(red: 0.94, green: 0.60, blue: 0.18) : hov ? Color(red: 0.80, green: 0.50, blue: 0.16) : Color(red: 0.70, green: 0.43, blue: 0.14)
            ctx.fill(Path(roundedRect: r, cornerRadius: 3), with: .color(col.opacity(dim)))
            ctx.fill(Path(CGRect(x: r.minX, y: r.minY, width: r.width, height: 2)), with: .color(.white.opacity(0.22 * dim)))
            if sel { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white), lineWidth: 1.5) }
            else if hov { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white.opacity(0.4)), lineWidth: 1) }
            var inner = ctx
            inner.clip(to: Path(r.insetBy(dx: 4, dy: 0)))
            if o.effect != nil || o.motion != nil {
                ctx.draw(Text("fx").font(.system(size: 8.5, weight: .bold)).foregroundColor(.yellow), at: CGPoint(x: r.maxX - 10, y: r.midY))
            }
            inner.draw(Text(store.project?.asset(o.assetId)?.fileName ?? "B-roll").font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                       at: CGPoint(x: r.minX + 5, y: r.midY), anchor: .leading)
        }

        // G lane: AI motion graphics + instant text overlays.
        let gDim = muted.contains("G") ? 0.32 : 1.0
        for (gr, s) in store.project?.placedGraphics ?? [] {
            let dx = overlayShift?.id == gr.id ? overlayShift!.dx : 0
            let r = trimmed(CGRect(x: x(s) + dx, y: gY + 2, width: max(4, CGFloat(gr.duration) * CGFloat(store.zoom) - 1), height: Self.gfx - 4), gr.id)
            let sel = gr.id == store.selectedGraphicID
            let hov = hoverPoint.map { r.contains($0) } ?? false
            let step = store.graphicSteps[gr.id]
            let base: Color = gr.status == .failed && step == nil ? Color(red: 0.75, green: 0.2, blue: 0.25)
                : (gr.status == .ready && step == nil) ? Color(red: 0.50, green: 0.30, blue: 0.82) : Color(red: 0.35, green: 0.3, blue: 0.45)
            ctx.fill(Path(roundedRect: r, cornerRadius: 3), with: .color(base.opacity((sel ? 1 : hov ? 0.95 : 0.85) * gDim)))
            if sel { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white), lineWidth: 1.5) }
            else if hov { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white.opacity(0.4)), lineWidth: 1) }
            if step != nil || gr.status != .ready {
                ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white.opacity(0.6)), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
            }
            var inner = ctx
            inner.clip(to: Path(r.insetBy(dx: 4, dy: 0)))
            if store.staleGraphics.contains(gr.id) && step == nil {
                ctx.fill(Path(ellipseIn: CGRect(x: r.maxX - 10, y: r.minY + 3, width: 7, height: 7)), with: .color(.yellow))
            }
            let tag = step.map { " · \($0)…" } ?? (gr.status == .failed ? " · failed" : gr.status == .ready ? (gr.version > 1 ? " · v\(gr.version)" : "") : " · stopped")
            inner.draw(Text(gr.label + tag).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                       at: CGPoint(x: r.minX + 5, y: r.midY), anchor: .leading)
        }
        for (tx, s) in store.project?.placedTitles ?? [] {
            let dx = overlayShift?.id == tx.id ? overlayShift!.dx : 0
            let r = trimmed(CGRect(x: x(s) + dx, y: gY + 2, width: max(4, CGFloat(tx.duration) * CGFloat(store.zoom) - 1), height: Self.gfx - 4), tx.id)
            let sel = tx.id == store.selectedTitleID
            let hov = hoverPoint.map { r.contains($0) } ?? false
            ctx.fill(Path(roundedRect: r, cornerRadius: 3), with: .color(Color(red: 0.12, green: 0.58, blue: 0.68).opacity((sel ? 1 : hov ? 0.95 : 0.85) * gDim)))
            if sel { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white), lineWidth: 1.5) }
            else if hov { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white.opacity(0.4)), lineWidth: 1) }
            var inner = ctx
            inner.clip(to: Path(r.insetBy(dx: 4, dy: 0)))
            inner.draw(Text("T · " + tx.text).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                       at: CGPoint(x: r.minX + 5, y: r.midY), anchor: .leading)
        }

        // Dissolves & J/L cuts.
        var cutAt = 0.0
        for (i, c) in clips.enumerated() {
            cutAt += c.gap
            if i > 0, c.gap < 0.01, let st = store.project?.style(at: i) {
                let px = x(cutAt)
                if st.dissolve > 0 {
                    let w = CGFloat(st.dissolve) * CGFloat(store.zoom) / 2
                    ctx.fill(Path { p in
                        p.move(to: CGPoint(x: px - w, y: vY)); p.addLine(to: CGPoint(x: px + w, y: vY + Self.video))
                        p.addLine(to: CGPoint(x: px + w, y: vY)); p.addLine(to: CGPoint(x: px - w, y: vY + Self.video)); p.closeSubpath()
                    }, with: .color(.white.opacity(0.32)))
                }
                if st.audioLead != 0 {
                    let ax = x(cutAt - st.audioLead)
                    ctx.stroke(Path { $0.move(to: CGPoint(x: ax, y: aY)); $0.addLine(to: CGPoint(x: ax, y: aY + Self.audio)) },
                               with: .color(.cyan), lineWidth: 2.5)
                    ctx.stroke(Path { $0.move(to: CGPoint(x: px, y: aY + Self.audio / 2)); $0.addLine(to: CGPoint(x: ax, y: aY + Self.audio / 2)) },
                               with: .color(.cyan), style: StrokeStyle(lineWidth: 1, dash: [3, 2]))
                }
            }
            cutAt += c.duration
        }

        // Punch-in zoom bar on top of V1.
        if let p = store.project, !p.punches.isEmpty {
            let placed = p.placedPunches
            for (k, z) in placed.enumerated() where z.punch.zoom > 1.001 {
                let end = k + 1 < placed.count ? placed[k + 1].start : p.duration
                let r = CGRect(x: x(z.start), y: Self.videoTop + 1, width: max(2, CGFloat(end - z.start) * CGFloat(store.zoom)), height: 2.5)
                ctx.fill(Path(r), with: .color(.yellow.opacity(min(1, 0.4 + (z.punch.zoom - 1) * 2.5))))
            }
        }

        // A2: music & sound effects (with real waveforms).
        let a2Dim = muted.contains("A2") ? 0.32 : 1.0
        for (so, s) in store.project?.placedSounds ?? [] {
            let dx = overlayShift?.id == so.id ? overlayShift!.dx : 0
            let len = min(so.duration, store.duration - s)
            let r = trimmed(CGRect(x: x(s) + dx, y: sY + 2, width: max(4, CGFloat(len) * CGFloat(store.zoom) - 1), height: Self.sfx - 4), so.id)
            let sel = so.id == store.selectedSoundID
            let hov = hoverPoint.map { r.contains($0) } ?? false
            let base = so.kind == .music ? Color(red: 0.14, green: 0.54, blue: 0.44) : Color(red: 0.78, green: 0.48, blue: 0.14)
            ctx.fill(Path(roundedRect: r, cornerRadius: 3), with: .color(base.opacity((sel ? 1 : hov ? 0.92 : 0.82) * a2Dim)))
            if let peaks = store.soundWaveforms[so.path], !peaks.isEmpty, r.width > 4 {
                var wf = Path()
                let mid = r.midY, maxH = r.height * 0.42
                var px = r.minX
                while px < r.maxX {
                    let srcT = so.srcIn + Double(px - r.minX) / store.zoom
                    let idx = min(peaks.count - 1, max(0, Int(srcT * 25)))
                    let h = max(0.5, CGFloat(peaks[idx]) * maxH)
                    wf.addRect(CGRect(x: px, y: mid - h, width: 1.5, height: h * 2))
                    px += 2.5
                }
                ctx.fill(wf, with: .color(.white.opacity(0.36 * a2Dim)))
            }
            if sel { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white), lineWidth: 1.5) }
            else if hov { ctx.stroke(Path(roundedRect: r, cornerRadius: 3), with: .color(.white.opacity(0.4)), lineWidth: 1) }
            var inner = ctx
            inner.clip(to: Path(r.insetBy(dx: 4, dy: 0)))
            inner.draw(Text((so.kind == .music ? "♪ " : "◆ ") + so.name).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                       at: CGPoint(x: r.minX + 5, y: r.midY), anchor: .leading)
        }

        // Mute dimming overlays on V1/A1.
        if muted.contains("V1") { ctx.fill(Path(CGRect(x: 0, y: vY, width: size.width, height: Self.video)), with: .color(.black.opacity(0.5))) }
        if muted.contains("A1") { ctx.fill(Path(CGRect(x: 0, y: aY, width: size.width, height: Self.audio)), with: .color(.black.opacity(0.5))) }

        // Markers on ruler.
        for m in store.project?.markers ?? [] {
            guard let at = store.project?.timelineTime(asset: m.assetId, source: m.source) else { continue }
            let px = x(at)
            ctx.fill(Path { p in p.move(to: CGPoint(x: px, y: 2)); p.addLine(to: CGPoint(x: px + 8, y: 7)); p.addLine(to: CGPoint(x: px, y: 12)); p.closeSubpath() }, with: .color(.green))
            ctx.stroke(Path { $0.move(to: CGPoint(x: px, y: 2)); $0.addLine(to: CGPoint(x: px, y: Self.ruler)) }, with: .color(.green), lineWidth: 1)
            ctx.draw(Text(m.note).font(.system(size: 8.5, weight: .medium)).foregroundColor(.green), at: CGPoint(x: px + 10, y: 7), anchor: .leading)
        }

        // V1 clip reorder ghost & Premiere glowing insert bar with triangles.
        if let m = moveX, let c = clips.first(where: { $0.id == m.id }) {
            let k = insertIndex(at: m.x)
            let starts = store.clipStarts + [store.duration]
            let ix = x(starts[min(k, starts.count - 1)])
            ctx.stroke(Path { $0.move(to: CGPoint(x: ix, y: vY - 5)); $0.addLine(to: CGPoint(x: ix, y: aY + Self.audio + 4)) },
                       with: .color(Self.premiereBlue), lineWidth: 3)
            // Top & bottom insert chevrons.
            ctx.fill(Path { p in p.move(to: CGPoint(x: ix - 5, y: vY - 7)); p.addLine(to: CGPoint(x: ix + 5, y: vY - 7)); p.addLine(to: CGPoint(x: ix, y: vY - 1)); p.closeSubpath() }, with: .color(.white))
            let w = CGFloat(c.duration * store.zoom)
            let ghost = CGRect(x: m.x - w / 2, y: vY + 5, width: w, height: Self.video - 10)
            ctx.fill(Path(roundedRect: ghost, cornerRadius: 3), with: .color(Self.premiereBlue.opacity(0.45)))
            ctx.stroke(Path(roundedRect: ghost, cornerRadius: 3), with: .color(.white), lineWidth: 1.5)
        }

        // Live Premiere trim bracket highlight when hovering a clip edge (or actively trimming).
        if let hp = hoverPoint, drag == nil, store.tool == .select, let edge = hoveredEdge(at: hp) {
            let ex = edge.x, y0 = edge.y0, y1 = edge.y1, arm: CGFloat = edge.left ? 5 : -5
            let bracket = Path { p in
                p.move(to: CGPoint(x: ex + arm, y: y0 + 2))
                p.addLine(to: CGPoint(x: ex, y: y0 + 2))
                p.addLine(to: CGPoint(x: ex, y: y1 - 2))
                p.addLine(to: CGPoint(x: ex + arm, y: y1 - 2))
            }
            ctx.stroke(bracket, with: .color(Color(red: 1.0, green: 0.35, blue: 0.30)), lineWidth: 2.2)
        }

        // Live snapped Razor guide line when Razor tool (C) is active.
        if store.tool == .razor, let hp = hoverPoint, hp.y > Self.ruler {
            let snap = store.snappedWithMatch(t(hp.x))
            let rx = x(snap.time)
            let (ry0, ry1): (CGFloat, CGFloat) = hp.y >= Self.brollTop && hp.y < Self.videoTop
                ? (Self.laneY(Self.track(atY: hp.y)), Self.laneY(Self.track(atY: hp.y)) + Self.laneH)
                : (vY, aY + Self.audio)
            ctx.stroke(Path { $0.move(to: CGPoint(x: rx, y: ry0)); $0.addLine(to: CGPoint(x: rx, y: ry1)) },
                       with: .color(Color(red: 1.0, green: 0.28, blue: 0.28)), lineWidth: 1.8)
            if let sTime = snap.snapLine {
                let sx = x(sTime)
                ctx.stroke(Path { $0.move(to: CGPoint(x: sx, y: Self.ruler)); $0.addLine(to: CGPoint(x: sx, y: size.height)) },
                           with: .color(.yellow.opacity(0.65)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
            }
        }

        // Magnetic Snap Guide Line across ALL tracks when a drag or trim locks onto a snap point!
        if let st = snapGuideTime {
            let sx = x(st)
            ctx.stroke(Path { $0.move(to: CGPoint(x: sx, y: Self.ruler)); $0.addLine(to: CGPoint(x: sx, y: size.height)) },
                       with: .color(Color.yellow.opacity(0.95)), lineWidth: 1.4)
            ctx.fill(Path { p in p.move(to: CGPoint(x: sx - 4, y: Self.ruler)); p.addLine(to: CGPoint(x: sx + 4, y: Self.ruler)); p.addLine(to: CGPoint(x: sx, y: Self.ruler + 5)); p.closeSubpath() },
                     with: .color(.yellow))
        }
    }

    /// An item's rectangle while one of its edges is being dragged.
    func trimmed(_ r: CGRect, _ id: String) -> CGRect {
        guard let tr = itemTrim, tr.id == id else { return r }
        return tr.left ? CGRect(x: r.minX + tr.dx, y: r.minY, width: max(4, r.width - tr.dx), height: r.height)
                       : CGRect(x: r.minX, y: r.minY, width: max(4, r.width + tr.dx), height: r.height)
    }

    func insertIndex(at px: CGFloat) -> Int {
        let starts = store.clipStarts + [store.duration]
        let tt = t(px)
        return starts.indices.min { abs(starts[$0] - tt) < abs(starts[$1] - tt) } ?? 0
    }

    /// Returns any trimmable edge under `p` for hover brackets and cursor feedback.
    func hoveredEdge(at p: CGPoint) -> (x: CGFloat, y0: CGFloat, y1: CGFloat, left: Bool)? {
        guard p.y > Self.ruler else { return nil }
        if let pr = store.project {
            var items: [(Double, Double, CGFloat, CGFloat)] = []
            if p.y < Self.brollTop {
                items = pr.placedGraphics.map { ($0.start, $0.graphic.duration, Self.ruler + 2, Self.ruler + Self.gfx - 2) }
                    + pr.placedTitles.map { ($0.start, $0.title.duration, Self.ruler + 2, Self.ruler + Self.gfx - 2) }
            } else if p.y < Self.videoTop {
                let k = Self.track(atY: p.y), ly = Self.laneY(k)
                items = pr.placedOverlays.filter { $0.overlay.videoTrack == k }.map { ($0.start, $0.overlay.duration, ly + 2, ly + Self.laneH - 2) }
            } else if p.y >= Self.soundTop {
                items = pr.placedSounds.map { ($0.start, min($0.sound.duration, store.duration - $0.start), Self.soundTop + 2, Self.soundTop + Self.sfx - 2) }
            }
            for (s, d, y0, y1) in items {
                if abs(p.x - x(s)) <= 7 { return (x(s), y0, y1, true) }
                if abs(p.x - x(s + d)) <= 7 { return (x(s + d), y0, y1, false) }
            }
        }
        if p.y >= Self.videoTop && p.y < Self.soundTop {
            var start = 0.0
            for c in store.clips {
                start += c.gap
                let x0 = x(start), x1 = x(start + c.duration)
                if abs(p.x - x0) <= 7 && p.x >= x0 - 1 { return (x0, Self.videoTop + 1, Self.audioTop + Self.audio - 1, true) }
                if abs(p.x - x1) <= 7 && p.x <= x1 + 1 { return (x1, Self.videoTop + 1, Self.audioTop + Self.audio - 1, false) }
                start += c.duration
            }
        }
        return nil
    }

    func itemEdge(at p: CGPoint) -> (id: String, left: Bool, start: Double, duration: Double)? {
        guard let pr = store.project else { return nil }
        var items: [(String, Double, Double)] = []
        if p.y >= Self.ruler && p.y < Self.brollTop {
            items = pr.placedGraphics.map { ($0.graphic.id, $0.start, $0.graphic.duration) }
                + pr.placedTitles.map { ($0.title.id, $0.start, $0.title.duration) }
        } else if p.y >= Self.brollTop && p.y < Self.videoTop {
            let k = Self.track(atY: p.y)
            items = pr.placedOverlays.filter { $0.overlay.videoTrack == k }.map { ($0.overlay.id, $0.start, $0.overlay.duration) }
        } else if p.y >= Self.soundTop {
            items = pr.placedSounds.map { ($0.sound.id, $0.start, min($0.sound.duration, store.duration - $0.start)) }
        }
        for (id, s, d) in items {
            if abs(p.x - x(s)) <= 7 { return (id, true, s, d) }
            if abs(p.x - x(s + d)) <= 7 { return (id, false, s, d) }
        }
        return nil
    }

    // MARK: - Interaction

    var dragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { g in
                if drag == nil { drag = beginDrag(at: g.startLocation) }
                switch drag {
                case .scrub:
                    store.player.pause()
                    let raw = t(g.location.x)
                    let target = g.startLocation.y <= Self.ruler ? raw : store.snappedWithMatch(raw).time
                    store.seek(target)
                    hud = (formatTime(store.currentTime, fps: store.fps), x(store.currentTime), 13)
                case .trim(let id, let left, let sx, let origDur, let origEdge):
                    let rawDelta = Double(g.location.x - sx) / store.zoom
                    let snapped = store.snappedWithMatch(origEdge + rawDelta, excluding: id)
                    let delta = snapped.time - origEdge
                    snapGuideTime = snapped.snapLine
                    store.trimPreview(clipID: id, leftEdge: left, delta: delta)
                    let newDur = max(0.04, left ? origDur - delta : origDur + delta)
                    hud = (String(format: "Δ %+.2fs  ·  %.2fs", delta, newDur), g.location.x, Self.videoTop - 10)
                case .overlay(let id, let s0, let dur, let sx, let lane):
                    let rawStart = max(0, s0 + Double(g.location.x - sx) / store.zoom)
                    let snapped = store.snappedSpan(start: rawStart, duration: dur, excluding: id)
                    snapGuideTime = snapped.snapLine
                    overlayShift = (id, CGFloat((snapped.start - s0) * store.zoom))
                    var trLabel = ""
                    if lane == .broll, g.location.y >= Self.brollTop, g.location.y < Self.videoTop {
                        let tr = Self.track(atY: g.location.y)
                        overlayTrack = (id, tr)
                        trLabel = "V\(tr) · "
                    }
                    let delta = snapped.start - s0
                    hud = (String(format: "%@%@ (%+.2fs)", trLabel, formatTime(snapped.start, fps: store.fps), delta),
                           x(snapped.start) + 40, max(16, g.location.y - 20))
                case .move(let id, let sx, let origStart, let origDur, let origGap, let clipIndex):
                    if abs(g.location.x - sx) > 3 || moveX != nil || isSliding {
                        let rawDelta = Double(g.location.x - sx) / store.zoom
                        let optionHeld = NSEvent.modifierFlags.contains(.option)
                        // Reorder only when holding Option OR dragging left past the previous clip's midpoint with no gap to slide into.
                        let prevClipMid: Double? = {
                            guard clipIndex > 0 else { return nil }
                            let starts = store.project?.clipStarts ?? store.clipStarts
                            let prevDur = store.project?.clips[clipIndex - 1].duration ?? 0
                            return starts[clipIndex - 1] + prevDur * 0.5
                        }()
                        let wantsReorder = optionHeld || (rawDelta < -origGap - 0.15 && prevClipMid.map { origStart + rawDelta < $0 } == true)
                        if wantsReorder {
                            if isSliding { store.trimPreview = nil; isSliding = false }
                            moveX = (id, g.location.x, sx)
                            let k = insertIndex(at: g.location.x)
                            let starts = store.clipStarts + [store.duration]
                            let at = starts[min(k, starts.count - 1)]
                            snapGuideTime = at
                            hud = ("Reorder before \(formatTime(at, fps: store.fps))", g.location.x, Self.videoTop - 12)
                        } else {
                            moveX = nil
                            isSliding = true
                            let clampedDelta = max(-origGap, rawDelta)
                            let snapped = store.snappedSpan(start: origStart + clampedDelta, duration: origDur, excluding: id)
                            let finalDelta = max(-origGap, snapped.start - origStart)
                            snapGuideTime = snapped.snapLine
                            store.slidePreview(clipID: id, delta: finalDelta)
                            hud = (String(format: "%@ (Δ %+.2fs)", formatTime(origStart + finalDelta, fps: store.fps), finalDelta),
                                   g.location.x, Self.videoTop - 12)
                        }
                    }
                case .trimItem(let id, let left, let sx, let origStart, let origDur):
                    let origEdge = left ? origStart : origStart + origDur
                    let rawDelta = Double(g.location.x - sx) / store.zoom
                    let snapped = store.snappedWithMatch(origEdge + rawDelta, excluding: id)
                    let delta = snapped.time - origEdge
                    snapGuideTime = snapped.snapLine
                    itemTrim = (id, left, CGFloat(delta * store.zoom))
                    let newDur = max(0.2, left ? origDur - delta : origDur + delta)
                    hud = (String(format: "Δ %+.2fs  ·  %.2fs", delta, newDur), g.location.x, max(16, g.location.y - 18))
                case .razor, .none: break
                }
            }
            .onEnded { g in
                snapGuideTime = nil
                hud = nil
                if case .move(let id, _, _, _, _, _) = drag {
                    if isSliding {
                        isSliding = false
                        store.commitSlide(clipID: id)
                    } else if let m = moveX {
                        store.moveStoryClip(id, toIndex: insertIndex(at: m.x))
                    } else {
                        selectOnly(clip: id)
                    }
                    moveX = nil
                } else if case .trimItem(let id, let left, _, _, _) = drag {
                    let dx = itemTrim?.dx ?? 0
                    itemTrim = nil
                    if abs(dx) > 0.5 { store.trimItem(id, leftEdge: left, delta: Double(dx) / store.zoom) }
                } else if case .razor = drag {
                    let p = g.startLocation
                    let cutT = store.snapped(t(p.x))
                    if p.y >= Self.brollTop && p.y < Self.videoTop,
                       let o = store.project?.placedOverlays.last(where: { $0.overlay.videoTrack == Self.track(atY: p.y) && cutT >= $0.start && cutT < $0.start + $0.overlay.duration }) {
                        store.splitOverlay(o.overlay.id, at: cutT)
                    } else if p.y >= Self.videoTop && p.y < Self.soundTop {
                        store.split(at: cutT)
                    }
                } else if case .trim(let id, _, _, _, _) = drag {
                    store.commitTrim(clipID: id)
                } else if case .overlay(let id, let s, _, let sx, let lane) = drag {
                    let to2 = s + Double(overlayShift?.dx ?? 0) / store.zoom
                    let newTrack = overlayTrack?.id == id ? overlayTrack?.track : nil
                    let oldTrack = store.project?.overlays.first { $0.id == id }?.videoTrack
                    let trackChanged = newTrack != nil && newTrack != oldTrack
                    if abs(g.location.x - sx) >= 3 || trackChanged {
                        let to = abs(g.location.x - sx) >= 3 ? to2 : s
                        overlayShift = nil
                        switch lane {
                        case .graphic: store.moveGraphic(id, to: to)
                        case .title: store.moveTitle(id, to: to)
                        case .broll:
                            if abs(g.location.x - sx) >= 3 { store.moveOverlay(id, to: to, track: trackChanged ? newTrack : nil) }
                            else if let newTrack { store.setTrack(id, newTrack) }
                        case .sound: store.moveSound(id, to: to)
                        }
                    }
                    overlayShift = nil; overlayTrack = nil
                } else if case .scrub = drag, abs(g.translation.width) < 3, g.startLocation.y > Self.ruler {
                    if g.startLocation.y >= Self.videoTop && g.startLocation.y < Self.soundTop {
                        if let cid = clipID(at: g.startLocation.x) {
                            selectOnly(clip: cid)
                        } else if let gi = gapIndex(at: g.startLocation.x) {
                            store.selectedGapIndex = gi
                            store.selectedClipID = nil; store.selectedOverlayID = nil; store.selectedGraphicID = nil
                            store.selectedTitleID = nil; store.selectedSoundID = nil; store.selectedWords = nil
                        } else {
                            selectOnly(clip: nil)
                        }
                    } else {
                        selectOnly(clip: nil)
                    }
                }
                drag = nil
            }
    }

    func clipID(at px: CGFloat) -> String? {
        let time = t(px)
        var start = 0.0
        for c in store.clips {
            start += c.gap
            if time >= start && time < start + c.duration { return c.id }
            start += c.duration
        }
        return nil
    }

    func gapIndex(at px: CGFloat) -> Int? {
        let time = t(px)
        var start = 0.0
        for (i, c) in store.clips.enumerated() {
            if c.gap > 0.01 && time >= start && time < start + c.gap { return i }
            start += c.gap + c.duration
        }
        return nil
    }

    func selectOnly(clip id: String?) {
        store.selectedClipID = id
        store.selectedGapIndex = nil
        store.selectedOverlayID = nil; store.selectedGraphicID = nil; store.selectedTitleID = nil; store.selectedSoundID = nil; store.selectedWords = nil
    }

    func beginDrag(at p: CGPoint) -> DragMode {
        guard p.y > Self.ruler else { return .scrub }
        if store.tool == .razor { return .razor }
        if let e = itemEdge(at: p) {
            store.selectedClipID = nil
            store.selectedOverlayID = store.project?.overlays.contains { $0.id == e.id } == true ? e.id : nil
            store.selectedGraphicID = store.project?.graphics.contains { $0.id == e.id } == true ? e.id : nil
            store.selectedTitleID = store.project?.titles.contains { $0.id == e.id } == true ? e.id : nil
            store.selectedSoundID = store.project?.sounds.contains { $0.id == e.id } == true ? e.id : nil
            return .trimItem(id: e.id, left: e.left, startX: p.x, origStart: e.start, origDuration: e.duration)
        }
        if p.y < Self.brollTop {
            let time = t(p.x)
            if let (tx, s) = store.project?.placedTitles.last(where: { time >= $0.start && time < $0.start + $0.title.duration }) {
                store.selectedTitleID = tx.id
                store.selectedGraphicID = nil; store.selectedOverlayID = nil; store.selectedClipID = nil; store.selectedSoundID = nil
                return .overlay(id: tx.id, start: s, duration: tx.duration, startX: p.x, lane: .title)
            }
            if let (gr, s) = store.project?.placedGraphics.last(where: { time >= $0.start && time < $0.start + $0.graphic.duration }) {
                store.selectedGraphicID = gr.id
                store.selectedTitleID = nil; store.selectedOverlayID = nil; store.selectedClipID = nil; store.selectedSoundID = nil
                return .overlay(id: gr.id, start: s, duration: gr.duration, startX: p.x, lane: .graphic)
            }
            return .scrub
        }
        if p.y < Self.videoTop {
            let time = t(p.x)
            let k = Self.track(atY: p.y)
            if let (o, s) = store.project?.placedOverlays.last(where: { $0.overlay.videoTrack == k && time >= $0.start && time < $0.start + $0.overlay.duration }) {
                store.selectedOverlayID = o.id
                store.selectedClipID = nil; store.selectedGraphicID = nil; store.selectedTitleID = nil; store.selectedSoundID = nil
                return .overlay(id: o.id, start: s, duration: o.duration, startX: p.x, lane: .broll)
            }
            return .scrub
        }
        if p.y >= Self.soundTop {
            let time = t(p.x)
            if let (so, s) = store.project?.placedSounds.last(where: { time >= $0.start && time < $0.start + $0.sound.duration }) {
                store.selectedSoundID = so.id
                store.selectedOverlayID = nil; store.selectedClipID = nil; store.selectedGraphicID = nil; store.selectedTitleID = nil
                return .overlay(id: so.id, start: s, duration: min(so.duration, store.duration - s), startX: p.x, lane: .sound)
            }
            return .scrub
        }
        var start = 0.0
        for (i, c) in store.clips.enumerated() {
            start += c.gap
            let x0 = x(start), x1 = x(start + c.duration)
            if abs(p.x - x0) <= 7 && p.x >= x0 - 1 {
                return .trim(clipID: c.id, left: true, startX: p.x, origDuration: c.duration, origEdge: start)
            }
            if abs(p.x - x1) <= 7 && p.x <= x1 + 1 {
                return .trim(clipID: c.id, left: false, startX: p.x, origDuration: c.duration, origEdge: start + c.duration)
            }
            if p.y >= Self.videoTop && p.y < Self.soundTop && p.x >= x0 && p.x < x1 {
                return .move(clipID: c.id, startX: p.x, origStart: start, origDuration: c.duration, origGap: c.gap, clipIndex: i)
            }
            start += c.duration
        }
        return .scrub
    }
}

/// Premiere Pro's iconic blue playhead: 5-sided shield handle inside the ruler + crisp 1.5 px needle spanning all tracks.
private struct PlayheadView: View {
    let height: CGFloat
    let rulerHeight: CGFloat
    private let blue = Color(red: 0.25, green: 0.58, blue: 1.0)

    var body: some View {
        ZStack(alignment: .top) {
            Rectangle()
                .fill(blue)
                .frame(width: 1.5, height: height)
                .shadow(color: .black.opacity(0.75), radius: 1, x: 0, y: 0)
            Path { p in
                p.move(to: CGPoint(x: 0, y: 2))
                p.addLine(to: CGPoint(x: 12, y: 2))
                p.addLine(to: CGPoint(x: 12, y: rulerHeight - 9))
                p.addLine(to: CGPoint(x: 6, y: rulerHeight - 1))
                p.addLine(to: CGPoint(x: 0, y: rulerHeight - 9))
                p.closeSubpath()
            }
            .fill(blue)
            .overlay(
                Path { p in
                    p.move(to: CGPoint(x: 0.5, y: 2.5))
                    p.addLine(to: CGPoint(x: 11.5, y: 2.5))
                }.stroke(Color.white.opacity(0.45), lineWidth: 1)
            )
            .frame(width: 12, height: rulerHeight)
        }
        .frame(width: 12, height: height)
    }
}
