import AppKit
import CutEngine
import SwiftUI

/// Premiere's Effect Controls: Motion (Position, Scale, Rotation) and Opacity for the selected clip, each with a
/// stopwatch for keyframes, values you drag or type, and arrows to jump between keyframes.
struct EffectControlsPanel: View {
    @ObservedObject var store: EditorStore

    var body: some View {
        if let target = store.controlTarget, let p = store.project {
            let m = store.controls
            let size = p.graphicSize
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    header(target, p)
                    if case .graphic(let g, _) = target {
                        GraphicControlsSection(store: store, g: g)
                    }
                    KeyStrip(store: store, motion: m, target: target)
                    section("Motion", reset: [.x, .y, .scale, .rotation]) {
                        row("Position", .x, m, extra: .y, format: "%.1f",
                            show: { $0 * size.width + size.width / 2 }, store: { ($0 - size.width / 2) / size.width },
                            showY: { $0 * size.height + size.height / 2 }, storeY: { ($0 - size.height / 2) / size.height }, step: 2)
                        row("Scale", .scale, m, format: "%.1f", step: 0.5, range: 0...1000)
                        row("Rotation", .rotation, m, format: "%.1f°", step: 0.5)
                    }
                    section("Opacity", reset: [.opacity]) {
                        row("Opacity", .opacity, m, format: "%.1f %%", step: 0.5, range: 0...100)
                    }
                    cropSection(m)
                    if case .graphic = target {
                    // Graphics carry no audio track.
                } else {
                    audioSection(target, p)
                }
                    fxSection(target, p)
                    Text("Click a value to type it, or drag left/right. Drag keyframe diamonds on the strip to retime (right-click to delete). Use Transform Box to move or scale directly on the preview.")
                        .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                .padding(12)
            }
        } else {
            Text("Select a clip on the timeline to see its Effect Controls.")
                .foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder func header(_ t: ControlTarget, _ p: Project) -> some View {
        HStack(spacing: 6) {
            switch t {
            case .clip(let c, _):
                Text("\(t.title) · \(p.asset(c.videoAsset)?.fileName ?? "Clip")").font(.headline).lineLimit(1)
            case .overlay(let o, _):
                Text("\(t.title) · \(p.asset(o.assetId)?.fileName ?? "B-roll")").font(.headline).lineLimit(1)
                Picker("Track", selection: Binding(get: { o.videoTrack }, set: { store.setTrack(o.id, $0) })) {
                    ForEach(2...5, id: \.self) { Text("V\($0)").tag($0) }
                }.labelsHidden().frame(width: 64).help("Video track: higher tracks are drawn on top")
            case .graphic(let g, _):
                Text("\(t.title) · \(g.label)").font(.headline).lineLimit(1)
            }
            Spacer()
            Toggle(isOn: $store.showTransformBox) {
                Image(systemName: "viewfinder")
            }
            .toggleStyle(.button).controlSize(.small)
            .help("Show interactive transform handles on the preview")
        }
    }

    @ViewBuilder func section<C: View>(_ title: String, reset: [EffectControls.Property], @ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(title).font(.subheadline.weight(.semibold))
                Spacer()
                Button { store.resetControls(reset) } label: { Image(systemName: "arrow.counterclockwise") }
                    .buttonStyle(.borderless).help("Reset \(title)")
            }
            content()
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.primary.opacity(0.05)))
    }

    /// One property: stopwatch, name, value (or X and Y), keyframe arrows.
    func row(_ name: String, _ prop: EffectControls.Property, _ m: EffectControls, extra: EffectControls.Property? = nil, format: String,
             show: @escaping (Double) -> Double = { $0 }, store toStore: @escaping (Double) -> Double = { $0 },
             showY: @escaping (Double) -> Double = { $0 }, storeY: @escaping (Double) -> Double = { $0 },
             step: Double, range: ClosedRange<Double>? = nil) -> some View {
        let t = store.controlTime
        let animated = m[prop].animated
        return HStack(spacing: 6) {
            Button {
                store.editControls { mm, tt in
                    mm[prop].toggleAnimation(at: tt)
                    if let extra { mm[extra].toggleAnimation(at: tt) }
                }
            } label: { Image(systemName: "stopwatch").foregroundStyle(animated ? Color.accentColor : .secondary) }
                .buttonStyle(.borderless).help(animated ? "Stop keyframing (keeps the value here)" : "Keyframe this at the playhead")
            Text(name).frame(width: 64, alignment: .leading)
            ScrubField(value: show(m[prop].at(t)), step: step, format: format, range: range, store: store) { v in
                store.editControls(live: true) { mm, tt in mm[prop].set(toStore(v), at: tt) }
            }
            if let extra {
                ScrubField(value: showY(m[extra].at(t)), step: step, format: format, range: nil, store: store) { v in
                    store.editControls(live: true) { mm, tt in mm[extra].set(storeY(v), at: tt) }
                }
            }
            Spacer(minLength: 4)
            if animated {
                Button { store.goToKey(prop, next: false) } label: { Image(systemName: "chevron.left") }.buttonStyle(.borderless)
                    .help("Previous keyframe")
                Button {
                    store.editControls { mm, tt in
                        mm[prop].toggleKey(at: tt)
                        if let extra { mm[extra].toggleKey(at: tt) }
                    }
                } label: { Image(systemName: m[prop].hasKey(at: t) ? "diamond.fill" : "diamond").foregroundStyle(Color.accentColor) }
                    .buttonStyle(.borderless).help("Add or remove a keyframe at the playhead")
                Button { store.goToKey(prop, next: true) } label: { Image(systemName: "chevron.right") }.buttonStyle(.borderless)
                    .help("Next keyframe")
                if m[prop].hasKey(at: t) {
                    Menu {
                        ForEach([("linear", "Linear"), ("ease", "Ease In-Out"), ("ease_in", "Ease In"), ("ease_out", "Ease Out")], id: \.0) { code, label in
                            Button {
                                store.setKeyEase(prop, extra: extra, code)
                            } label: {
                                if m[prop].ease(at: t) == code { Label(label, systemImage: "checkmark") } else { Text(label) }
                            }
                        }
                    } label: {
                        Image(systemName: m[prop].ease(at: t) == "linear" ? "line.diagonal" : "point.topleft.down.to.point.bottomright.curvepath")
                            .foregroundStyle(m[prop].ease(at: t) == "linear" ? Color.secondary : Color.accentColor)
                    }
                    .menuStyle(.borderlessButton).frame(width: 22)
                    .help("Keyframe easing curve")
                }
            }
        }
        .font(.system(size: 12))
    }

    @ViewBuilder func cropSection(_ m: EffectControls) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Crop & Flip").font(.subheadline.weight(.semibold))
                Spacer()
                Button {
                    store.editControls { mm, _ in
                        mm.cropTop = nil; mm.cropBottom = nil; mm.cropLeft = nil; mm.cropRight = nil
                        mm.flipH = nil; mm.flipV = nil
                    }
                } label: { Image(systemName: "arrow.counterclockwise") }
                    .buttonStyle(.borderless).help("Reset Crop & Flip")
            }
            HStack(spacing: 8) {
                Text("Top").frame(width: 44, alignment: .leading)
                ScrubField(value: m.cropTop ?? 0, step: 0.5, format: "%.0f %%", range: 0...99, store: store) { v in
                    store.editControls(live: true) { mm, _ in mm.cropTop = v > 0.01 ? v : nil }
                }
                Text("Bottom").frame(width: 48, alignment: .leading)
                ScrubField(value: m.cropBottom ?? 0, step: 0.5, format: "%.0f %%", range: 0...99, store: store) { v in
                    store.editControls(live: true) { mm, _ in mm.cropBottom = v > 0.01 ? v : nil }
                }
            }
            HStack(spacing: 8) {
                Text("Left").frame(width: 44, alignment: .leading)
                ScrubField(value: m.cropLeft ?? 0, step: 0.5, format: "%.0f %%", range: 0...99, store: store) { v in
                    store.editControls(live: true) { mm, _ in mm.cropLeft = v > 0.01 ? v : nil }
                }
                Text("Right").frame(width: 48, alignment: .leading)
                ScrubField(value: m.cropRight ?? 0, step: 0.5, format: "%.0f %%", range: 0...99, store: store) { v in
                    store.editControls(live: true) { mm, _ in mm.cropRight = v > 0.01 ? v : nil }
                }
            }
            HStack(spacing: 8) {
                Toggle("Flip H", isOn: Binding(get: { m.flipH == true }, set: { v in
                    store.editControls { mm, _ in mm.flipH = v ? true : nil }
                })).toggleStyle(.button).controlSize(.small)
                Toggle("Flip V", isOn: Binding(get: { m.flipV == true }, set: { v in
                    store.editControls { mm, _ in mm.flipV = v ? true : nil }
                })).toggleStyle(.button).controlSize(.small)
            }
        }
        .font(.system(size: 12))
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.primary.opacity(0.05)))
    }

    @ViewBuilder func audioSection(_ t: ControlTarget, _ p: Project) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            switch t {
            case .clip(let c, _):
                let db = p.gainDb(of: c)
                HStack {
                    Text("Audio Volume").font(.subheadline.weight(.semibold))
                    Spacer()
                    Text(String(format: "%+.1f dB", db)).font(.system(size: 11, design: .monospaced)).foregroundStyle(.secondary)
                    Button { store.setTargetClipGain(0) } label: { Image(systemName: "arrow.counterclockwise") }
                        .buttonStyle(.borderless).help("Reset Volume to 0 dB")
                }
                Slider(value: Binding(get: { db }, set: { store.setTargetClipGain($0, live: true) }), in: -30...12) { editing in
                    if editing { store.beginControlsEdit() } else { store.endControlsEdit() }
                }
            case .overlay(let o, _):
                let pct = Double(o.volume) * 100
                HStack {
                    Text("B-roll Audio").font(.subheadline.weight(.semibold))
                    Spacer()
                    Text(o.volume <= 0.001 ? "Muted" : String(format: "%.0f%%", pct)).font(.system(size: 11, design: .monospaced)).foregroundStyle(.secondary)
                    Button { store.setTargetOverlayVolume(0) } label: { Image(systemName: "arrow.counterclockwise") }
                        .buttonStyle(.borderless).help("Mute B-roll")
                }
                Slider(value: Binding(get: { Double(o.volume) }, set: { store.setTargetOverlayVolume(Float($0), live: true) }), in: 0...1) { editing in
                    if editing { store.beginControlsEdit() } else { store.endControlsEdit() }
                }
            case .graphic:
                EmptyView()
            }
        }
        .font(.system(size: 12))
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.primary.opacity(0.05)))
    }

    @ViewBuilder func fxSection(_ t: ControlTarget, _ p: Project) -> some View {
        let fx: String? = {
            switch t {
            case .clip(let c, _): return p.effect(of: c)
            case .overlay(let o, _): return o.effect
            case .graphic: return nil
            }
        }()
        if let fx {
            HStack {
                Text("fx").font(.caption.weight(.bold)).foregroundStyle(.yellow)
                Text(ClipEffect.labels[fx] ?? fx)
                Spacer()
                Button("Remove") { store.applyEffect(nil) }.controlSize(.small)
            }
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.primary.opacity(0.05)))
        }
    }
}

/// A number you drag left and right to change, or click to type, like Premiere's blue values.
struct ScrubField: View {
    let value: Double
    let step: Double
    let format: String
    let range: ClosedRange<Double>?
    @ObservedObject var store: EditorStore
    let onChange: (Double) -> Void
    @State private var editing = false
    @State private var text = ""
    @State private var dragStart: Double?
    @FocusState private var focused: Bool

    func clamp(_ v: Double) -> Double { range.map { min($0.upperBound, max($0.lowerBound, v)) } ?? v }

    var body: some View {
        if editing {
            TextField("", text: $text)
                .textFieldStyle(.roundedBorder).frame(width: 72).focused($focused)
                .onAppear { focused = true }
                .onSubmit { commit() }
                .onChange(of: focused) { _, f in if !f { commit() } }
        } else {
            Text(String(format: format, value))
                .foregroundStyle(Color.accentColor)
                .monospacedDigit()
                .frame(minWidth: 56, alignment: .leading)
                .contentShape(Rectangle())
                .onHover { $0 ? NSCursor.resizeLeftRight.set() : NSCursor.arrow.set() }
                .gesture(DragGesture(minimumDistance: 2)
                    .onChanged { g in
                        if dragStart == nil { dragStart = value; store.beginControlsEdit() }
                        let fine = NSEvent.modifierFlags.contains(.option) ? 0.1 : 1
                        onChange(clamp(dragStart! + Double(g.translation.width) * step * fine))
                    }
                    .onEnded { _ in dragStart = nil; store.endControlsEdit() })
                .onTapGesture { text = String(format: "%.2f", value); editing = true }
        }
    }

    func commit() {
        guard editing else { return }
        editing = false
        let cleaned = text.filter { "0123456789.-".contains($0) }
        guard let v = Double(cleaned) else { return }
        store.beginControlsEdit()
        onChange(clamp(v))
        store.endControlsEdit()
    }
}

/// The clip's length with its keyframes as draggable diamonds and the playhead; click to jump, drag to retime,
/// right-click to delete.
struct KeyStrip: View {
    @ObservedObject var store: EditorStore
    let motion: EffectControls
    let target: ControlTarget
    @State private var dragging: (orig: Double, current: Double)?

    var body: some View {
        let sp = target.span
        GeometryReader { geo in
            let w = max(1, geo.size.width)
            let x = { (src: Double) -> CGFloat in CGFloat(max(0, min(1, (src - sp.srcIn) / max(0.01, sp.length)))) * w }
            let src = { (px: CGFloat) -> Double in sp.srcIn + Double(max(0, min(1, px / w))) * sp.length }
            ZStack(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: 3).fill(Color.primary.opacity(0.08))
                ForEach(motion.keyTimes, id: \.self) { k in
                    let shown = dragging?.orig == k ? dragging!.current : k
                    Image(systemName: "diamond.fill").font(.system(size: 10))
                        .foregroundStyle(dragging?.orig == k ? Color.yellow : Color.accentColor)
                        .frame(width: 16, height: 18)
                        .contentShape(Rectangle())
                        .position(x: x(shown), y: 9)
                        .gesture(DragGesture(minimumDistance: 0)
                            .onChanged { g in
                                if abs(g.translation.width) > 2 || dragging != nil {
                                    dragging = (k, src(x(k) + g.translation.width))
                                }
                            }
                            .onEnded { g in
                                if let d = dragging {
                                    dragging = nil
                                    store.moveKeys(from: d.orig, to: d.current)
                                } else if let tl = store.timelineTime(ofControlTime: k) {
                                    store.seek(tl)
                                }
                            })
                        .contextMenu {
                            Button("Jump to Keyframe") { if let tl = store.timelineTime(ofControlTime: k) { store.seek(tl) } }
                            Button("Delete Keyframe", role: .destructive) { store.removeKeys(at: k) }
                        }
                }
                Rectangle().fill(Color.red).frame(width: 1.5, height: 18).position(x: x(store.controlTime), y: 9)
                    .allowsHitTesting(false)
            }
        }
        .frame(height: 20)
        .help("Keyframes on this clip: click to jump, drag to move, right-click to delete")
    }
}

/// Unified Premiere-style Essential Graphics controls inside Effect Controls: instant text/colour edits, layout
/// (Overlay vs Explainer Card), instant duration resize, version switcher, and AI redesign prompt.
struct GraphicControlsSection: View {
    @ObservedObject var store: EditorStore
    let g: Graphic
    @State private var change = ""
    @State private var texts: [String] = []
    @State private var edited: [String: String] = [:]
    @State private var colors: [String] = []
    @State private var pending: DispatchWorkItem?

    var body: some View {
        let step = store.graphicSteps[g.id]
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Graphic Content").font(.subheadline.weight(.semibold))
                Spacer()
                let versions = store.projectDir.map { GraphicStudio.versions($0, g.id) } ?? []
                if versions.count > 1 {
                    Picker("", selection: Binding(get: { g.version }, set: { store.useGraphicVersion($0) })) {
                        ForEach(versions, id: \.self) { Text("v\($0)").tag($0) }
                    }.labelsHidden().frame(width: 58).help("Switch rendered versions")
                }
                Button { store.revealGraphicFiles() } label: { Image(systemName: "folder") }
                    .buttonStyle(.borderless).help("Show HyperFrames HTML files in Finder")
                Button(role: .destructive) { store.removeSelectedGraphic() } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless).help("Remove graphic")
            }

            if let step {
                HStack(spacing: 6) { ProgressView().controlSize(.mini); Text(step + "…").foregroundStyle(.secondary) }
            } else if g.status == .failed {
                Text(g.message ?? "Design failed.").foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
                Button("Try Again") { store.retryGraphic(g.id) }
            } else if g.status != .ready {
                Text("Stopped before finishing.").foregroundStyle(.secondary)
                Button("Carry On") { store.retryGraphic(g.id) }
            }

            if step == nil && store.staleGraphics.contains(g.id) {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
                    Text("Words underneath changed.").font(.caption)
                    Spacer()
                    Button("Re-time") { store.updateGraphicToEdit(g.id) }
                }
            }

            HStack {
                Text("Layout").foregroundStyle(.secondary).frame(width: 52, alignment: .leading)
                Picker("", selection: Binding(get: { g.layout == "card" ? "card" : "overlay" }, set: { v in
                    store.setGraphicLayout(g.id, v == "card" ? "card" : nil)
                })) {
                    Text("Overlay").tag("overlay")
                    Text("Explainer Card").tag("card")
                }
                .pickerStyle(.segmented).labelsHidden()
            }

            HStack {
                Stepper(String(format: "Length %.1f s", g.duration),
                        value: Binding(get: { g.duration }, set: { store.resizeGraphic(g.id, to: $0) }),
                        in: 0.3...(g.captions ? 3600 : 120), step: 0.5)
                if g.needsRender == true && step == nil {
                    Spacer()
                    Button("Update Preview") { store.rerenderGraphicNow(g.id) }
                }
            }

            if step == nil, (g.status == .ready || g.needsRender == true) {
                if !texts.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Text (instant)").font(.caption).foregroundStyle(.secondary)
                        ForEach(texts, id: \.self) { t in
                            TextField("", text: Binding(get: { edited[t] ?? t }, set: { v in
                                edited[t] = v
                                pending?.cancel()
                                let w = DispatchWorkItem { commit(t) }
                                pending = w
                                DispatchQueue.main.asyncAfter(deadline: .now() + 0.8, execute: w)
                            }))
                            .textFieldStyle(.roundedBorder)
                            .onSubmit { pending?.cancel(); commit(t) }
                        }
                    }
                }
                if !colors.isEmpty {
                    HStack {
                        Text("Colours").font(.caption).foregroundStyle(.secondary)
                        ForEach(colors.prefix(6), id: \.self) { c in
                            ColorPicker("", selection: Binding(get: { Color(hex: c) }, set: { new in
                                if let h = new.hex, h != c { store.replaceInGraphic(g.id, c, h); reload() }
                            }), supportsOpacity: false).labelsHidden()
                        }
                    }
                }
            }

            HStack {
                TextField("AI redesign… (e.g. bold red, faster in)", text: $change, axis: .vertical).lineLimit(1...3)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(send)
                Button("Redesign", action: send).disabled(change.trimmingCharacters(in: .whitespaces).isEmpty || step != nil)
            }

            DisclosureGroup("Brief") {
                ScrollView {
                    Text(([g.brief] + g.revisions.map { "Then: " + $0 }).joined(separator: "\n\n"))
                        .font(.caption).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: 90)
            }
        }
        .font(.system(size: 12))
        .controlSize(.small)
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.primary.opacity(0.05)))
        .onAppear(perform: reload)
        .onChange(of: g.id) { _, _ in reload(); change = "" }
    }

    func reload() { texts = store.graphicTexts(g.id); colors = store.graphicColors(g.id); edited = [:] }
    func commit(_ t: String) {
        guard let new = edited[t], new != t, !new.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        store.replaceInGraphic(g.id, t, new)
        reload()
    }
    func send() {
        let c = change.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !c.isEmpty else { return }
        store.reviseSelectedGraphic(c, seconds: nil)
        change = ""
    }
}
