import AppKit
import AVFoundation
import CutEngine
import SwiftUI

/// Lets clips be opened from Finder ("Open With" / dropping on the Dock icon / `open -a`).
final class AppDelegate: NSObject, NSApplicationDelegate {
    static var pendingOpen: (([URL]) -> Void)?
    static var queued: [URL] = []
    /// Files opened from the Finder (or `open`): several clips at once become one project.
    func application(_ application: NSApplication, open urls: [URL]) {
        if let h = Self.pendingOpen { h(urls) } else { Self.queued += urls }
    }
}

@main
struct BangOnEditorApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var store = EditorStore()

    init() {
        NSApplication.shared.setActivationPolicy(.regular)
        DispatchQueue.main.async { NSApp.activate(ignoringOtherApps: true) }
    }

    var body: some Scene {
        WindowGroup("Bang On Pro") {
            ContentView(store: store)
                .frame(minWidth: 1120, minHeight: 720)
                .preferredColorScheme(.dark)
                .onAppear {
                    AppDelegate.pendingOpen = { urls in Task { @MainActor in store.open(urls) } }
                    if !AppDelegate.queued.isEmpty { store.open(AppDelegate.queued) }
                    AppDelegate.queued = []
                }
        }
        .handlesExternalEvents(matching: [])
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("New Project from Clips…") { store.chooseImport() }.keyboardShortcut("i")
                Button("Add Clips…") { store.chooseAdd() }.keyboardShortcut("i", modifiers: [.command, .shift]).disabled(store.project == nil)
                Button("Open Project…") { store.chooseOpen() }.keyboardShortcut("o")
                Menu("Open Recent") {
                    ForEach(store.recents.prefix(12)) { r in Button(r.name) { store.openProject(at: r.path) } }
                }
                Button("Close Project") { store.closeProject() }.keyboardShortcut("w", modifiers: [.command, .shift]).disabled(store.project == nil)
                Divider()
                Button("Project Versions…") { store.showVersions = true }.disabled(store.project == nil)
                Toggle("Play from Proxies", isOn: $store.useProxies)
                Toggle("Play Graphics Live (instant changes)", isOn: $store.liveGraphics)
            }
            CommandGroup(replacing: .undoRedo) {
                Button("Undo") { store.undo() }.keyboardShortcut("z").disabled(!store.canUndo)
                Button("Redo") { store.redo() }.keyboardShortcut("z", modifiers: [.command, .shift]).disabled(!store.canRedo)
            }
            CommandMenu("Edit Cut") {
                Button("Add Edit (Split at Playhead)") { store.splitAtPlayhead() }.keyboardShortcut("k")
                Button("Ripple Trim Previous Edit to Playhead  (Q)") { store.rippleTrim(toPlayhead: true) }
                Button("Ripple Trim Next Edit to Playhead  (W)") { store.rippleTrim(toPlayhead: false) }
                Button("Mark In  (I)") { store.markIn = store.currentTime }
                Button("Mark Out  (O)") { store.markOut = store.currentTime }
                Button("Extract In to Out  (')") { store.extractMarked() }
                Button("Apply Cross Dissolve at Nearest Cut") { store.applyTransition("dissolve") }.keyboardShortcut("d")
                Button("Copy Timeline Item") { store.copySelection() }
                Button("Paste at Playhead") { store.pasteAtPlayhead() }
                Button("Zoom to Fit  (\\)") { store.zoomToFit() }
                Button(store.snapping ? "Turn Snapping Off  (S)" : "Turn Snapping On  (S)") { store.snapping.toggle() }
                Button("Auto-Edit Everything") { store.autoEdit() }.disabled(store.project == nil || store.busy)
                Button("Delete Selected  (⌫)") { store.deleteSelectedClip() }
                Divider()
                ForEach(Pacing.allCases, id: \.self) { p in
                    Button("Pacing: \(p.label)") { store.setPacing(p) }
                }
            }
            CommandMenu("Timeline") {
                Button("Add B-roll at Playhead…") { store.chooseBroll() }.keyboardShortcut("b", modifiers: [.command, .shift]).disabled(store.project == nil)
                Button("Remove Selected B-roll  (⌫)") { store.removeSelectedOverlay() }.disabled(store.selectedOverlayID == nil)
                Divider()
                Button("Dissolve at Nearest Cut") { store.toggleDissolve() }.keyboardShortcut("t")
                Button("Sound Earlier at Nearest Cut (J-cut)") { store.nudgeSound(0.25) }.keyboardShortcut("[", modifiers: [.command, .option])
                Button("Sound Later at Nearest Cut (L-cut)") { store.nudgeSound(-0.25) }.keyboardShortcut("]", modifiers: [.command, .option])
                Divider()
                Button("Add Marker  (M)") { store.addMarkerHere() }
                Divider()
                Button("Add Text Overlay  (T)") { store.addTextHere() }
                    .keyboardShortcut("t", modifiers: [.command, .shift]).disabled(store.project == nil)
                Button("New Graphic at Playhead…") { store.showNewGraphic = true }
                    .keyboardShortcut("g", modifiers: [.command]).disabled(store.project == nil)
                Button("Remove Selected Graphic  (⌫)") { store.removeSelectedGraphic() }.disabled(store.selectedGraphicID == nil)
                Divider()
                Button("Add Music at Playhead…") { store.chooseSound(.music) }.keyboardShortcut("m", modifiers: [.command, .shift])
                Button("Add Sound Effect at Playhead…") { store.chooseSound(.sfx) }.keyboardShortcut("k", modifiers: [.command, .shift])
                Toggle("Subtitles", isOn: Binding(get: { store.project?.subtitles != nil }, set: { store.setSubtitles($0) }))
                    .keyboardShortcut("c", modifiers: [.command, .shift]).disabled(store.project == nil)
                Button("Captions…") { store.showCaptions = true }.disabled(store.project == nil)
                Button("Colour…") { store.showColor = true }.keyboardShortcut("l", modifiers: [.command, .shift]).disabled(store.project == nil)
                Button("Match a Reference Video…") { store.chooseReference() }.disabled(store.project == nil || store.busy)
                Button("Remove Selected Sound  (⌫)") { store.removeSelectedSound() }.disabled(store.selectedSoundID == nil)
            }
            CommandMenu("Export") {
                Button("Movie — HEVC, full resolution…") { store.exportMovie(.hevcHigh) }.keyboardShortcut("e")
                Button("Movie — ProRes 422 master…") { store.exportMovie(.proResMaster) }
                Button("Export on Higgsfield GPU (Experimental)…") { store.openCloudGPUExport() }.keyboardShortcut("e", modifiers: [.command, .shift]).disabled(store.project == nil || !CloudGPU.experimentalEnabled)
                Divider()
                Button("Timeline for Premiere / Resolve (XML)…") { store.exportPremiere() }
                Button("Timeline for Resolve (OTIO)…") { store.exportTimeline() }
                Divider()
                Toggle("Bring Loudness to −14 LUFS (YouTube)", isOn: Binding(get: { store.project?.mix.loudness != nil },
                                                                            set: { store.setLoudness($0 ? -14 : nil) }))
            }
        }
        Settings { SettingsView(store: store) }
    }
}

/// What the app opens on: start a project, open one, or pick up a recent one in one click.
struct StartView: View {
    @ObservedObject var store: EditorStore
    @State private var checks: [Tools.ToolCheck] = []

    var missingRequired: [Tools.ToolCheck] { checks.filter { $0.required && !$0.installed } }

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 18) {
                Text("Bang On Pro").font(.system(size: 28, weight: .bold))
                Text("Drop clips anywhere in this window to start a project, or drop a project folder to open it.")
                    .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                Button { store.chooseImport() } label: {
                    Label("New Project from Clips…", systemImage: "plus.rectangle.on.rectangle").frame(maxWidth: .infinity, alignment: .leading)
                }
                .controlSize(.large).buttonStyle(.borderedProminent).keyboardShortcut("i")
                Button { store.chooseOpen() } label: {
                    Label("Open Project…", systemImage: "folder").frame(maxWidth: .infinity, alignment: .leading)
                }
                .controlSize(.large)
                if !missingRequired.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Label("Setup needed (\(missingRequired.count))", systemImage: "exclamationmark.triangle.fill")
                                .font(.caption.weight(.semibold)).foregroundStyle(.orange)
                            Spacer()
                            Button("Recheck") { checks = Tools.checkEnvironment() }.controlSize(.mini)
                        }
                        ForEach(missingRequired) { item in
                            VStack(alignment: .leading, spacing: 1) {
                                Text(item.name).font(.caption.weight(.medium))
                                Text(item.installHint).font(.system(size: 10, design: .monospaced)).foregroundStyle(.secondary).textSelection(.enabled)
                            }
                        }
                    }
                    .padding(10)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.orange.opacity(0.12)))
                }
                Spacer()
                Button("Show Projects Folder in Finder") { NSWorkspace.shared.open(URL(fileURLWithPath: EditorStore.projectsRoot)) }
                    .buttonStyle(.link)
            }
            .padding(32)
            .frame(width: 340)
            .frame(maxHeight: .infinity)
            .background(.quaternary.opacity(0.4))

            VStack(alignment: .leading, spacing: 0) {
                Text("Recent Projects").font(.headline).padding(.horizontal, 24).padding(.top, 28).padding(.bottom, 10)
                if store.recents.isEmpty {
                    Text("No projects yet. Start one with your clips.").foregroundStyle(.secondary).padding(24)
                    Spacer()
                } else {
                    List(store.recents) { r in
                        Button { store.openProject(at: r.path) } label: {
                            HStack(spacing: 12) {
                                Image(systemName: "film").font(.title2).foregroundStyle(.secondary).frame(width: 32)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(r.name).font(.body.weight(.medium)).lineLimit(1)
                                    Text(r.folder).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                                }
                                Spacer()
                                Text(r.modified, format: .relative(presentation: .named)).font(.caption).foregroundStyle(.secondary)
                            }
                            .padding(.vertical, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button("Open") { store.openProject(at: r.path) }
                            Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: r.path)]) }
                            Button("Remove from List") { store.forgetRecent(r.path) }
                        }
                    }
                    .listStyle(.inset)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .onAppear {
            store.refreshRecents()
            checks = Tools.checkEnvironment()
        }
    }
}

/// Bang On Pro › Settings…: AI provider, projects folder, Pexels key, opt-in SFX folders and CLI tool status.
struct SettingsView: View {
    @ObservedObject var store: EditorStore
    @State private var key = Stock.apiKey ?? ""
    @State private var saved = false
    @State private var projectsRoot = EditorStore.projectsRoot
    @State private var sfxFolders: [String] = []
    @State private var checks: [Tools.ToolCheck] = []
    @State private var hfKeyID = CloudGPU.apiCredentials?.keyID ?? ""
    @State private var hfKeySecret = CloudGPU.apiCredentials?.keySecret ?? ""
    @State private var cloudGPUEnabled = CloudGPU.experimentalEnabled
    @State private var hfSaved = false
    @State private var hfSettings = CloudGPU.savedSettings
    @State private var mcpStatus = CloudGPU.checkMCPStatus()

    var body: some View {
        Form {
            Section("AI Provider") {
                Picker("Active AI", selection: Binding(
                    get: { store.aiProvider },
                    set: { store.setAIProvider($0); checks = Tools.checkEnvironment() }
                )) {
                    ForEach(AIProvider.allCases) { p in
                        Text(p == .auto ? "Auto (first installed)" : p.shortSubtitle).tag(p)
                    }
                }
                .pickerStyle(.menu)
                ForEach(AIProvider.concrete) { p in
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: p.isInstalled ? "checkmark.circle.fill" : "circle.dashed")
                            .foregroundStyle(p.isInstalled ? .green : .secondary)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(p.shortSubtitle).font(.system(size: 12, weight: .medium))
                            Text(p.isInstalled ? "Installed and ready" : p.installHint)
                                .font(.system(size: 10, design: p.isInstalled ? .default : .monospaced))
                                .foregroundStyle(.secondary).textSelection(.enabled)
                        }
                    }
                }
            }
            Section("Cloud GPU (Higgsfield) — Experimental") {
                Toggle("Enable experimental Cloud GPU export (rents paid GPUs and spends Higgsfield credits)", isOn: $cloudGPUEnabled)
                    .onChange(of: cloudGPUEnabled) { _, on in CloudGPU.experimentalEnabled = on }
                Text("Off by default. Requires Claude Code with Higgsfield MCP. You approve an hourly credit cap before each export.")
                    .font(.caption).foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    Image(systemName: mcpStatus.hasAny ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                        .foregroundStyle(mcpStatus.hasAny ? .green : .orange)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Higgsfield MCP (\(CloudGPU.mcpURL))").font(.system(size: 12, weight: .medium))
                        Text("Claude: \(mcpStatus.claudeConnected ? "Connected" : "Not connected") · Antigravity: \(mcpStatus.antigravityConfigured ? "Configured" : "Not configured") · Codex: \(mcpStatus.codexConfigured ? "Configured" : "Not configured")")
                            .font(.system(size: 10)).foregroundStyle(.secondary)
                    }
                }
                Text("GPU rental uses Higgsfield MCP OAuth — no API key needed. Credits come from your Higgsfield account.")
                    .font(.caption).foregroundStyle(.secondary)
                HStack {
                    TextField("Default GPU (e.g. L40S, H100, B300)", text: $hfSettings.gpuType)
                    TextField("Max cr/hr", value: $hfSettings.maxCreditsPerHour, format: .number).frame(width: 90)
                }
                Toggle("Auto-stop GPU immediately after export finishes", isOn: $hfSettings.autoStopAfterExport)
                HStack {
                    Button("Save GPU Defaults") { CloudGPU.saveSettings(hfSettings) }
                    Button("Recheck MCP") { mcpStatus = CloudGPU.checkMCPStatus() }
                }
                Divider()
                Text("Optional Developer API Key (open.higgsfield.ai — separate prepaid balance)").font(.caption).foregroundStyle(.secondary)
                TextField("API Key ID (optional)", text: $hfKeyID)
                SecureField("API Key Secret (optional)", text: $hfKeySecret)
                HStack {
                    Button("Save API Key") { CloudGPU.saveAPICredentials(keyID: hfKeyID, keySecret: hfKeySecret); hfSaved = true }
                    if hfSaved { Text(CloudGPU.apiCredentials == nil ? "Removed" : "Saved").font(.caption).foregroundStyle(.secondary) }
                }
            }
            Section("Projects Folder") {
                HStack {
                    Text((projectsRoot as NSString).abbreviatingWithTildeInPath).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    Button("Choose…") {
                        let p = NSOpenPanel(); p.canChooseFiles = false; p.canChooseDirectories = true
                        if p.runModal() == .OK, let u = p.url {
                            EditorStore.setProjectsRoot(u.path); projectsRoot = EditorStore.projectsRoot
                        }
                    }
                    Button("Default") { EditorStore.setProjectsRoot(""); projectsRoot = EditorStore.projectsRoot }
                }
            }
            Section("Stock Footage (Pexels)") {
                SecureField("API key", text: $key)
                Text("Lets Ask download stock clips for B-roll and graphics. Free key at pexels.com/api.")
                    .font(.caption).foregroundStyle(.secondary)
                HStack {
                    Button("Save") { Stock.saveKey(key); saved = true }
                    if saved { Text(Stock.apiKey == nil ? "Removed" : "Saved").font(.caption).foregroundStyle(.secondary) }
                }
            }
            Section("Sound Effects Folders") {
                Text("The built-in SFX pack is always included. Add extra local folders here (opt-in).")
                    .font(.caption).foregroundStyle(.secondary)
                ForEach(sfxFolders.filter { $0 != SoundLibrary.packFolder }, id: \.self) { folder in
                    HStack {
                        Text((folder as NSString).abbreviatingWithTildeInPath).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Button(role: .destructive) {
                            sfxFolders = SoundLibrary.removeFolder(folder).folders
                        } label: { Image(systemName: "trash") }.buttonStyle(.borderless)
                    }
                }
                Button("Add SFX Folder…") {
                    let p = NSOpenPanel(); p.canChooseFiles = false; p.canChooseDirectories = true
                    if p.runModal() == .OK, let u = p.url {
                        sfxFolders = SoundLibrary.addFolder(u.path).folders
                    }
                }
            }
            Section("Tools & Dependencies") {
                ForEach(checks) { c in
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: c.installed ? "checkmark.circle.fill" : (c.required ? "xmark.circle.fill" : "minus.circle"))
                            .foregroundStyle(c.installed ? .green : (c.required ? .red : .secondary))
                        VStack(alignment: .leading, spacing: 1) {
                            Text(c.name + (c.required ? "" : " (optional)")).font(.system(size: 12, weight: .medium))
                            Text(c.installed ? c.detail : c.installHint)
                                .font(.system(size: 10, design: c.installed ? .default : .monospaced))
                                .foregroundStyle(.secondary).textSelection(.enabled)
                        }
                    }
                }
                Button("Recheck") { checks = Tools.checkEnvironment() }
            }
        }
        .formStyle(.grouped)
        .frame(width: 580, height: 700)
        .onAppear {
            projectsRoot = EditorStore.projectsRoot
            sfxFolders = SoundLibrary.cached().folders
            checks = Tools.checkEnvironment()
            mcpStatus = CloudGPU.checkMCPStatus()
            hfSettings = CloudGPU.savedSettings
        }
    }
}

struct ContentView: View {
    @ObservedObject var store: EditorStore
    @State private var dropTarget = false

    var body: some View {
        Group {
            if store.project == nil && !store.busy { StartView(store: store) } else { editor }
        }
        .onDrop(of: [.fileURL], isTargeted: $dropTarget) { providers in
            // Several files dropped together become one project (or join the open one); a project folder opens.
            let group = DispatchGroup()
            var urls: [URL] = []
            let lock = NSLock()
            for p in providers {
                group.enter()
                _ = p.loadObject(ofClass: URL.self) { url, _ in
                    if let url { lock.lock(); urls.append(url); lock.unlock() }
                    group.leave()
                }
            }
            group.notify(queue: .main) {
                let sorted = urls.sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }
                Task { @MainActor in
                    if store.project != nil, !sorted.contains(where: { EditorStore.projectFile(in: $0) != nil }) { store.addClips(sorted) } else { store.open(sorted) }
                }
            }
            return true
        }
        .overlay { if dropTarget { RoundedRectangle(cornerRadius: 8).stroke(Color.accentColor, lineWidth: 4).padding(4) } }
        .alert("Something went wrong", isPresented: Binding(get: { store.errorMessage != nil }, set: { if !$0 { store.errorMessage = nil } })) {
            Button("OK") { store.errorMessage = nil }
        } message: { Text(store.errorMessage ?? "") }
    }

    var editor: some View {
        VStack(spacing: 0) {
            toolbar
            Divider()
            HSplitView {
                VStack(spacing: 0) {
                    PlayerView(player: store.player, onReady: { store.holdFrame = nil })
                        .background(Color(red: 0.06, green: 0.06, blue: 0.07))
                        .overlay {
                            if let img = store.holdFrame {
                                Image(decorative: img, scale: 1).resizable().aspectRatio(contentMode: .fit)
                                    .frame(maxWidth: .infinity, maxHeight: .infinity).background(Color(red: 0.06, green: 0.06, blue: 0.07))
                                    .allowsHitTesting(false)
                            }
                        }
                        .overlay {
                            GeometryReader { geo in
                                let rs = store.renderSize
                                let k = min(geo.size.width / max(1, rs.width), geo.size.height / max(1, rs.height))
                                let rect = CGRect(x: (geo.size.width - rs.width * k) / 2, y: (geo.size.height - rs.height * k) / 2,
                                                  width: rs.width * k, height: rs.height * k)
                                ZStack {
                                    LiveGraphicsLayer(store: store, videoRect: rect)
                                    SubtitleOverlay(store: store, videoRect: rect)
                                }
                            }
                            .allowsHitTesting(false)
                        }
                        .overlay {
                            if store.showTransformBox, store.controlTarget != nil {
                                GeometryReader { geo in
                                    let rs = store.renderSize
                                    let k = min(geo.size.width / max(1, rs.width), geo.size.height / max(1, rs.height))
                                    let rect = CGRect(x: (geo.size.width - rs.width * k) / 2, y: (geo.size.height - rs.height * k) / 2,
                                                      width: rs.width * k, height: rs.height * k)
                                    TransformBoxOverlay(store: store, videoRect: rect)
                                }
                            }
                        }
                        .overlay { if store.project == nil { emptyState } }
                        .sheet(isPresented: $store.showNewGraphic) { NewGraphicSheet(store: store) }
                        .sheet(isPresented: $store.showCaptions) { CaptionsSheet(store: store) }
                        .sheet(isPresented: $store.showVersions) { VersionsSheet(store: store) }
                        .sheet(isPresented: $store.showColor) { ColorSheet(store: store) }
                        .sheet(isPresented: $store.showCloudGPUExport) { CloudGPUExportSheet(store: store) }
                    transport
                }
                .background(Color(red: 0.11, green: 0.11, blue: 0.125))
                .frame(minWidth: 640)
                SidePanel(store: store)
                    .background(Color(red: 0.12, green: 0.12, blue: 0.135))
                    .frame(minWidth: 290, idealWidth: 350, maxWidth: 480)
            }
            Divider()
            TimelineView(store: store)
            statusBar
        }
        .background(Color(red: 0.10, green: 0.10, blue: 0.115))
    }

    var toolbar: some View {
        HStack(spacing: 10) {
            Text(store.project?.name ?? "Bang On Pro").font(.headline)
            if let a = store.primaryAsset {
                Text("\(a.width)×\(a.height) · \(String(format: "%.2f", a.fps)) fps").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Button { store.closeProject() } label: { Label("Projects", systemImage: "square.grid.2x2") }.help("All projects (⇧⌘W)")
            Button { store.chooseImport() } label: { Label("New", systemImage: "plus") }.help("New project from clips (⌘I)")
            if store.project != nil {
                Picker("Aspect", selection: Binding(get: { store.project?.aspectRatio ?? .source }, set: { store.setAspectRatio($0) })) {
                    ForEach(AspectRatio.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                .labelsHidden().frame(width: 78)
                .help("Sequence aspect ratio (Source, 16:9, 9:16 Reels/Shorts, 1:1)")
                Picker("Pacing", selection: Binding(get: { store.project?.pacing ?? .tight }, set: { store.setPacing($0) })) {
                    ForEach(Pacing.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                .pickerStyle(.segmented)
                .frame(width: 210)
                .help("How much of each pause to keep")
                Picker("", selection: $store.tool) {
                    Image(systemName: "cursorarrow").help("Selection tool (V)").tag(EditTool.select)
                    Image(systemName: "scissors").help("Razor tool (C)").tag(EditTool.razor)
                }
                .pickerStyle(.segmented).labelsHidden().frame(width: 72)
                Toggle(isOn: $store.snapping) { Image(systemName: "arrow.left.and.line.vertical.and.arrow.right") }
                    .toggleStyle(.button).help("Snapping (S)")
                Button { store.addTextHere() } label: { Image(systemName: "textformat") }
                    .help("Add instant text overlay at playhead (T)")
                Toggle(isOn: $store.showTransformBox) { Image(systemName: "viewfinder") }
                    .toggleStyle(.button).help("Interactive transform handles on preview")
                Button { store.autoEdit() } label: { Label("Auto-Edit", systemImage: "wand.and.stars") }
                    .buttonStyle(.borderedProminent).disabled(store.busy || store.project == nil)
                    .help("The AI makes the full first edit: cuts, B-roll, graphics, subtitles, sound")
                Button { store.undo() } label: { Image(systemName: "arrow.uturn.backward") }.disabled(!store.canUndo).help("Undo ⌘Z")
                Button { store.redo() } label: { Image(systemName: "arrow.uturn.forward") }.disabled(!store.canRedo).help("Redo ⇧⌘Z")
                if store.activeGPUSessionID != nil || !store.liveGPURentals.isEmpty {
                    Button {
                        store.stopCloudGPU()
                    } label: {
                        HStack(spacing: 5) {
                            Circle().fill(Color.orange).frame(width: 7, height: 7)
                            Text("GPU Live · Stop").font(.system(size: 11, weight: .semibold))
                        }
                        .padding(.horizontal, 8).padding(.vertical, 4)
                        .background(RoundedRectangle(cornerRadius: 6).fill(Color.red.opacity(0.22)))
                        .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.red.opacity(0.6), lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                    .help("Stop running Higgsfield GPU box immediately to halt billing")
                }
                Menu {
                    Button("Movie — HEVC, full resolution") { store.exportMovie(.hevcHigh) }
                    Button("Movie — ProRes 422 master") { store.exportMovie(.proResMaster) }
                    Divider()
                    Button("Export on Higgsfield GPU (Experimental)…") { store.openCloudGPUExport() }
                        .disabled(!CloudGPU.experimentalEnabled)
                    Divider()
                    Button("Timeline for Premiere / Resolve (XML)") { store.exportPremiere() }
                    Button("Timeline for Resolve (OTIO)") { store.exportTimeline() }
                } label: { Label("Export", systemImage: "square.and.arrow.up") }
                .frame(width: 96)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 7)
        .background(Color(red: 0.135, green: 0.135, blue: 0.15))
    }

    var transport: some View {
        HStack(spacing: 12) {
            Text(formatTime(store.currentTime, fps: store.fps))
                .font(.system(size: 14, weight: .semibold, design: .monospaced))
                .foregroundStyle(Color(red: 0.30, green: 0.64, blue: 1.0))
                .frame(minWidth: 96, alignment: .leading)
                .help("Playhead timecode")
            Spacer()
            HStack(spacing: 14) {
                Button { store.jumpToEdit(-1) } label: { Image(systemName: "backward.end.fill") }.help("Previous edit (↑)")
                Button { store.step(frames: -1) } label: { Image(systemName: "backward.frame.fill") }.help("Back one frame (←)")
                Button { store.togglePlay() } label: {
                    Image(systemName: store.isPlaying ? "pause.fill" : "play.fill")
                        .font(.system(size: 15, weight: .semibold))
                        .frame(width: 26, height: 22)
                        .background(RoundedRectangle(cornerRadius: 5).fill(Color.white.opacity(0.08)))
                }.help("Play / pause (Space)")
                Button { store.step(frames: 1) } label: { Image(systemName: "forward.frame.fill") }.help("Forward one frame (→)")
                Button { store.jumpToEdit(1) } label: { Image(systemName: "forward.end.fill") }.help("Next edit (↓)")
                Divider().frame(height: 14)
                Button { store.splitAtPlayhead() } label: { Image(systemName: "scissors") }.help("Add edit at playhead (⌘K)").disabled(store.project == nil)
                Button { store.addMarkerHere() } label: { Image(systemName: "bookmark") }.help("Add marker (M)").disabled(store.project == nil)
                Toggle(isOn: $store.showTransformBox) { Image(systemName: "viewfinder") }
                    .toggleStyle(.button).controlSize(.small).help("Toggle transform box on preview")
            }
            Spacer()
            Text(formatTime(store.duration, fps: store.fps))
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(.secondary)
            HStack(spacing: 5) {
                Button { store.zoom = max(4, store.zoom / 1.4) } label: { Image(systemName: "minus.magnifyingglass").foregroundStyle(.secondary) }
                Slider(value: Binding(get: { log(store.zoom) }, set: { store.zoom = exp($0) }), in: log(4)...log(800)).frame(width: 105)
                Button { store.zoom = min(800, store.zoom * 1.4) } label: { Image(systemName: "plus.magnifyingglass").foregroundStyle(.secondary) }
                Button { store.zoomToFit() } label: { Image(systemName: "arrow.left.and.right.square").foregroundStyle(.secondary) }.help("Zoom to fit (\\)")
            }
        }
        .buttonStyle(.borderless)
        .padding(.horizontal, 14).padding(.vertical, 7)
        .background(Color(red: 0.135, green: 0.135, blue: 0.15))
    }

    var statusBar: some View {
        HStack {
            if store.busy { ProgressView().controlSize(.small) }
            if let p = store.exportProgress { ProgressView(value: Double(p)).frame(width: 160) }
            Text(store.status).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            Spacer()
            if let ps = store.proxyStatus {
                ProgressView().controlSize(.mini)
                Text(ps).font(.caption).foregroundStyle(.secondary)
            }
            Text("Space play · J K L · I/O · V select · C razor · T text · ⌘K cut · Q/W ripple · S snap · Pinch zoom · \\ fit · ⌘Z undo")
                .font(.caption2).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 12).padding(.vertical, 5)
        .background(Color(red: 0.11, green: 0.11, blue: 0.125))
    }

    var emptyState: some View {
        VStack(spacing: 12) {
            if store.busy {
                ProgressView()
                Text(store.status).foregroundStyle(.white)
            } else {
                Image(systemName: "film.stack").font(.system(size: 44)).foregroundStyle(.white.opacity(0.6))
                Text("Drop your clips here (one or a whole shoot), or").foregroundStyle(.white.opacity(0.8))
                Button("Choose Clips…") { store.chooseImport() }
            }
        }
    }
}

/// AVPlayerLayer in a plain view: frame-accurate, no built-in controls.
struct PlayerView: NSViewRepresentable {
    let player: AVPlayer
    var onReady: () -> Void = {}

    final class LayerView: NSView {
        let playerLayer = AVPlayerLayer()
        var observation: NSKeyValueObservation?
        override init(frame: NSRect) {
            super.init(frame: frame)
            playerLayer.videoGravity = .resizeAspect
            playerLayer.backgroundColor = NSColor.black.cgColor
            layer = playerLayer
            wantsLayer = true
        }
        required init?(coder: NSCoder) { fatalError() }
    }

    func makeNSView(context: Context) -> LayerView {
        let v = LayerView()
        v.playerLayer.player = player
        let ready = onReady
        v.observation = v.playerLayer.observe(\.isReadyForDisplay, options: [.new]) { layer, _ in
            if layer.isReadyForDisplay { DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { ready() } }
        }
        return v
    }
    func updateNSView(_ v: LayerView, context: Context) {}
}

/// Premiere-style interactive transform bounding box over the preview: drag inside to move Position (snaps to
/// frame centre with golden guides), drag any corner handle to adjust Scale. Shows live 60 fps box + numeric HUD.
struct TransformBoxOverlay: View {
    @ObservedObject var store: EditorStore
    let videoRect: CGRect
    @State private var moveStart: (x: Double, y: Double)?
    @State private var livePos: (x: Double, y: Double)?
    @State private var scaleStart: Double?
    @State private var liveScale: Double?
    @State private var snapCenterX = false
    @State private var snapCenterY = false

    var body: some View {
        let s = store.controls.at(store.controlTime)
        let curScale = liveScale ?? s.scale
        let curX = livePos?.x ?? s.x
        let curY = livePos?.y ?? s.y
        let k = max(0.05, curScale / 100)
        let boxW = videoRect.width * k
        let boxH = videoRect.height * k
        let cx = videoRect.midX + CGFloat(curX) * videoRect.width
        let cy = videoRect.midY + CGFloat(curY) * videoRect.height
        let corners: [(CGFloat, CGFloat)] = [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)]
        let dragging = moveStart != nil || scaleStart != nil

        ZStack {
            // Magnetic center snap guides (like Premiere's Program Monitor guides).
            if snapCenterX {
                Rectangle().fill(Color.yellow.opacity(0.85))
                    .frame(width: 1, height: videoRect.height)
                    .position(x: videoRect.midX, y: videoRect.midY)
                    .allowsHitTesting(false)
            }
            if snapCenterY {
                Rectangle().fill(Color.yellow.opacity(0.85))
                    .frame(width: videoRect.width, height: 1)
                    .position(x: videoRect.midX, y: videoRect.midY)
                    .allowsHitTesting(false)
            }

            Rectangle()
                .stroke(Color(red: 0.30, green: 0.64, blue: 1.0), lineWidth: 1.5)
                .background(Color(red: 0.30, green: 0.64, blue: 1.0).opacity(dragging ? 0.08 : 0.03))
                .frame(width: boxW, height: boxH)
                .position(x: cx, y: cy)
                .gesture(DragGesture(minimumDistance: 1)
                    .onChanged { g in
                        if moveStart == nil { moveStart = (s.x, s.y); store.beginControlsEdit() }
                        var nx = moveStart!.x + Double(g.translation.width / max(1, videoRect.width))
                        var ny = moveStart!.y + Double(g.translation.height / max(1, videoRect.height))
                        // Magnetic snap to center axes within ~1.5% of frame.
                        if abs(nx) < 0.015 { nx = 0; snapCenterX = true } else { snapCenterX = false }
                        if abs(ny) < 0.015 { ny = 0; snapCenterY = true } else { snapCenterY = false }
                        livePos = (nx, ny)
                        store.editControls(live: true) { m, t in m.x.set(nx, at: t); m.y.set(ny, at: t) }
                    }
                    .onEnded { _ in
                        moveStart = nil; livePos = nil; snapCenterX = false; snapCenterY = false
                        store.endControlsEdit()
                    })

            // Center anchor reticle.
            Circle().stroke(Color(red: 0.30, green: 0.64, blue: 1.0), lineWidth: 1.5)
                .frame(width: 8, height: 8)
                .position(x: cx, y: cy)
                .allowsHitTesting(false)

            ForEach(0..<4, id: \.self) { i in
                let (dx, dy) = corners[i]
                let hx = cx + dx * boxW, hy = cy + dy * boxH
                Rectangle()
                    .fill(Color.white)
                    .overlay(Rectangle().stroke(Color(red: 0.30, green: 0.64, blue: 1.0), lineWidth: 1.5))
                    .frame(width: 9, height: 9)
                    .position(x: hx, y: hy)
                    .gesture(DragGesture(minimumDistance: 1)
                        .onChanged { g in
                            if scaleStart == nil { scaleStart = s.scale; store.beginControlsEdit() }
                            let startDist = max(12, hypot(dx * videoRect.width * (scaleStart! / 100), dy * videoRect.height * (scaleStart! / 100)))
                            let nowDist = max(8, hypot(g.location.x - cx, g.location.y - cy))
                            var next = max(5, min(600, scaleStart! * Double(nowDist / startDist)))
                            if abs(next - 100) < 1.5 { next = 100 }
                            liveScale = next
                            store.editControls(live: true) { m, t in m.scale.set(next, at: t) }
                        }
                        .onEnded { _ in
                            scaleStart = nil; liveScale = nil; store.endControlsEdit()
                        })
            }

            if dragging {
                let rs = store.renderSize
                Text(String(format: "Scale %.0f%% · X %.0f · Y %.0f", curScale, curX * rs.width + rs.width / 2, curY * rs.height + rs.height / 2))
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(RoundedRectangle(cornerRadius: 5).fill(Color.black.opacity(0.82)))
                    .overlay(RoundedRectangle(cornerRadius: 5).stroke(Color.white.opacity(0.18), lineWidth: 1))
                    .position(x: videoRect.midX, y: max(videoRect.minY + 20, cy - boxH / 2 - 18))
                    .allowsHitTesting(false)
            }
        }
    }
}

/// Higgsfield Cloud GPU Export sheet: inspect render bundle, fetch live GPU pricing (free), approve hourly cap,
/// rent & render with NVIDIA NVENC, and auto-stop the box as soon as the finished video downloads.
struct CloudGPUExportSheet: View {
    @ObservedObject var store: EditorStore
    @Environment(\.dismiss) private var dismiss
    @State private var preset: Exporter.Preset = .hevcHigh
    @State private var settings = CloudGPU.savedSettings
    @State private var mcpStatus = CloudGPU.checkMCPStatus()

    private var presetChoices: [(Exporter.Preset, String)] {
        [(.hevcHigh, "HEVC (NVENC GPU)"), (.h264High, "H.264 (NVENC GPU)"), (.proResMaster, "ProRes 422 Master")]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Export on Higgsfield GPU").font(.title3.bold())
                    Text("Rent an on-demand NVIDIA GPU via Higgsfield MCP, render with NVENC, download, and auto-stop.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button { dismiss() } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                    .buttonStyle(.plain)
            }

            // MCP connection banner
            HStack(spacing: 8) {
                Image(systemName: mcpStatus.hasAny ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                    .foregroundStyle(mcpStatus.hasAny ? .green : .orange)
                VStack(alignment: .leading, spacing: 1) {
                    Text(mcpStatus.hasAny ? "Higgsfield MCP Connected (OAuth — no API key needed)" : "Higgsfield MCP Not Detected")
                        .font(.system(size: 12, weight: .semibold))
                    Text("Claude: \(mcpStatus.claudeConnected ? "Ready" : "Off") · Antigravity: \(mcpStatus.antigravityConfigured ? "Configured" : "Off") · Codex: \(mcpStatus.codexConfigured ? "Configured" : "Off")")
                        .font(.caption2).foregroundStyle(.secondary)
                }
                Spacer()
                Button("Load Live GPUs") { store.refreshCloudGPUs() }
                    .controlSize(.small)
                    .disabled(store.cloudGPUBusy)
                    .help("Free read-only query of available Higgsfield GPUs and credit pricing")
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color.white.opacity(0.05)))

            // Pre-flight bundle summary
            if let b = store.cloudBundleSummary {
                HStack(spacing: 10) {
                    Image(systemName: "film.stack").foregroundStyle(.secondary)
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Render bundle ready: \(b.files.count) media file\(b.files.count == 1 ? "" : "s") · \(ByteCountFormatter.string(fromByteCount: b.totalBytes, countStyle: .file))")
                            .font(.system(size: 12, weight: .medium))
                        Text("Media already cached in \(b.remoteWorkspaceDir)/media is skipped on re-exports.")
                            .font(.caption2).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Show Script") {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: b.scriptPath)])
                    }
                    .controlSize(.small)
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.white.opacity(0.04)))
            }

            Form {
                Picker("Output Codec", selection: $preset) {
                    Text("HEVC (NVENC GPU)").tag(Exporter.Preset.hevcHigh)
                    Text("H.264 (NVENC GPU)").tag(Exporter.Preset.h264High)
                    Text("ProRes 422 Master").tag(Exporter.Preset.proResMaster)
                }
                .onChange(of: preset) { _, next in store.prepareCloudBundlePreview(preset: next) }

                if !store.cloudGPUs.isEmpty {
                    Picker("GPU Tier", selection: $settings.gpuType) {
                        ForEach(store.cloudGPUs) { g in
                            Text(g.label).tag(g.gpuType)
                        }
                    }
                    .onChange(of: settings.gpuType) { _, next in
                        if let g = store.cloudGPUs.first(where: { $0.gpuType == next }), g.creditsPerHour > 0 {
                            settings.maxCreditsPerHour = ceil(g.creditsPerHour * 1.1)
                        }
                    }
                } else {
                    TextField("GPU Type (e.g. L40S, H100, B200, B300)", text: $settings.gpuType)
                }

                if !store.liveGPURentals.isEmpty {
                    Picker("Live GPU Session", selection: Binding(
                        get: { settings.reuseSessionID ?? "" },
                        set: { settings.reuseSessionID = $0.isEmpty ? nil : $0 }
                    )) {
                        Text("Rent a fresh GPU box").tag("")
                        ForEach(store.liveGPURentals) { r in
                            Text("Reuse \(r.gpuType) (\(r.sessionID.prefix(8))… · \(r.status))").tag(r.sessionID)
                        }
                    }
                }

                HStack {
                    Text("Max Credits / Hour Cap")
                    Spacer()
                    TextField("50", value: $settings.maxCreditsPerHour, format: .number)
                        .frame(width: 80).multilineTextAlignment(.trailing)
                    Text("cr/hr").font(.caption).foregroundStyle(.secondary)
                }

                Stepper("Auto-pause idle safeguard: \(settings.autoPauseMinutes) min",
                        value: $settings.autoPauseMinutes, in: 5...60, step: 5)

                Toggle("Auto-stop GPU immediately after export finishes", isOn: $settings.autoStopAfterExport)
            }
            .formStyle(.grouped)
            .frame(height: 245)

            if !store.cloudGPUStatus.isEmpty || store.cloudGPUBusy {
                HStack(spacing: 8) {
                    if store.cloudGPUBusy { ProgressView().controlSize(.small) }
                    Text(store.cloudGPUStatus).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                    Spacer()
                }
            }

            HStack {
                if let sid = store.activeGPUSessionID ?? store.liveGPURentals.first?.sessionID {
                    Button(role: .destructive) {
                        store.stopCloudGPU(sessionID: sid)
                    } label: {
                        Label("Stop Running GPU", systemImage: "stop.circle.fill")
                    }
                    .disabled(store.cloudGPUBusy)
                }
                Spacer()
                Button("Close") { dismiss() }
                Button {
                    store.startCloudGPUExport(preset: preset, settings: settings)
                } label: {
                    Label(settings.reuseSessionID == nil ? "Rent GPU & Export…" : "Render on Live GPU…",
                          systemImage: "bolt.fill")
                }
                .buttonStyle(.borderedProminent)
                .disabled(store.cloudGPUBusy || !mcpStatus.hasAny || settings.gpuType.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(18)
        .frame(width: 560)
        .onAppear {
            mcpStatus = CloudGPU.checkMCPStatus()
            settings = CloudGPU.savedSettings
            store.prepareCloudBundlePreview(preset: preset)
        }
    }
}
