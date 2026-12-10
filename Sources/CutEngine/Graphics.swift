import AVFoundation
import CryptoKit
import Foundation

// MARK: - Model

/// A motion graphic designed from scratch for one moment of the edit. A design agent writes it as an
/// HTML/GSAP composition (HyperFrames) in its own folder, checks it over the real footage, and it is
/// rendered to ProRes 4444 with transparency, which plays over the edit like a layer of its own.
/// Like B-roll it is pinned to a moment of the main footage, so it moves with the edit.
public struct Graphic: Codable, Equatable, Identifiable {
    public enum Status: String, Codable { case queued, designing, rendering, ready, failed }

    public var id: String
    /// Short name for the timeline ("Raphae lower third", "100% stat").
    public var label: String
    /// The design brief: what the editor asked for, written up with everything the designer needs.
    public var brief: String
    /// Later change requests, oldest first (the ones already made).
    public var revisions: [String] = []
    /// A change request waiting to be made; nil with status queued means a first design.
    public var pending: String?
    public var anchorAsset: String
    public var anchorSource: Double
    public var duration: Double
    /// The rendered version in use (0 = none yet) and its movie (absolute path, ProRes 4444 with alpha).
    public var version = 0
    public var movie: String?
    public var status: Status = .queued
    /// The designer's note on the last version, or what went wrong.
    public var message: String?
    /// Captions: the designer gets every word with its timing and shows them all, in the style briefed.
    public var captions = false
    /// The words (and their timing) the current version was designed to. When the edit changes them,
    /// the graphic is out of date and can be updated.
    public var speechKey: String?
    /// Instant changes made without the designer: position and size (applied by the editor, no re-render).
    public var nudge: Nudge?
    /// Text or colours were changed by hand since the last render: rendered again at export.
    public var needsRender: Bool?
    /// Video or picture files the graphic shows inside it (a split screen of stock clips): copied into its assets.
    public var files: [String]?
    /// It covers the whole picture (measured on the render): subtitles step aside while it is up.
    public var fullFrame: Bool?
    /// "card": a full-screen explainer card with the speaker shrunk into a box on the right while it is up.
    public var layout: String?
    /// Full Effect Controls on this graphic (position, scale, rotation, opacity, crop, flip, keyframes).
    public var motion: EffectControls?

    public struct Nudge: Codable, Equatable {
        /// Shares of the frame (+ right, + down) and size (1 = as designed).
        public var x = 0.0, y = 0.0, scale = 1.0
        public init(x: Double = 0, y: Double = 0, scale: Double = 1) { self.x = x; self.y = y; self.scale = scale }
        public var isIdentity: Bool { abs(x) < 1e-4 && abs(y) < 1e-4 && abs(scale - 1) < 1e-4 }
    }

    public init(id: String = "g" + UUID().uuidString.prefix(8).lowercased(), label: String, brief: String,
                anchorAsset: String, anchorSource: Double, duration: Double) {
        self.id = id; self.label = label; self.brief = brief
        self.anchorAsset = anchorAsset; self.anchorSource = anchorSource; self.duration = duration
    }
    public var isBusy: Bool { status == .queued || status == .designing || status == .rendering }
}

/// The house look and style every design starts from. All optional: the designer follows the brief first.
public struct Brand: Codable, Equatable {
    public var font = ""
    public var colors: [String] = []
    /// Free notes on the house style ("bold MrBeast-style yellow-on-black pop-ups, chunky outlines").
    public var style = ""
    /// A logo file the designer may use.
    public var logo: String?
    public init() {}
    public var isEmpty: Bool { font.isEmpty && colors.isEmpty && style.isEmpty && logo == nil }
    /// True when the style notes were written by matching a reference video, not by the editor.
    public var isFromReference: Bool { style.hasPrefix("Match the style of the reference video") }
    public var summary: String {
        var s: [String] = []
        if !font.isEmpty { s.append("font \(font)") }
        if !colors.isEmpty { s.append("colours \(colors.joined(separator: ", "))") }
        if !style.isEmpty { s.append("style: \(style)") }
        if let logo { s.append("logo \((logo as NSString).lastPathComponent)") }
        return s.joined(separator: "; ")
    }
}

extension Project {
    /// Where each graphic sits on the timeline now (graphics whose moment was cut out are left off).
    public var placedGraphics: [(graphic: Graphic, start: Double)] {
        graphics.compactMap { g in timelineTime(asset: g.anchorAsset, source: g.anchorSource).map { (g, $0) } }
            .filter { $0.start < duration }
    }

    /// The footage that sets the edit's frame size and rate: the first clip with a picture (a sound recorder's
    /// file has none), else any camera.
    public var pictureAsset: MediaAsset? {
        clips.lazy.compactMap { self.asset($0.videoAsset) }.first { !$0.isAudioOnly } ?? media.first { !$0.isAudioOnly }
    }

    /// The size graphics are designed at: follows `aspectRatio`, or 1920×1080 / 1080×1920 from the source.
    public var graphicSize: CGSize {
        if aspectRatio != .source { return aspectRatio.size(source: CGSize(width: 1920, height: 1080)) }
        guard let a = pictureAsset, a.height > a.width else { return CGSize(width: 1920, height: 1080) }
        return CGSize(width: 1080, height: 1920)
    }
}

// MARK: - Studio

/// Runs the design of one graphic, start to finish: folder, references, the design agent, checks, render.
/// Lets `limit` jobs run at once.
public actor Gate {
    let limit: Int
    var running = 0
    var waiting: [CheckedContinuation<Void, Never>] = []
    public init(_ limit: Int) { self.limit = limit }
    public func enter() async {
        if running < limit { running += 1; return }
        await withCheckedContinuation { waiting.append($0) }
    }
    public func leave() {
        if waiting.isEmpty { running -= 1 } else { waiting.removeFirst().resume() }
    }
}

public enum GraphicStudio {
    /// Three graphics are designed at once (each is a Claude Code session plus a headless browser render).
    public static let designers = Gate(3)
    public static let hyperframes = "hyperframes@0.9.67"
    private static let runtimeSHA256 = "86a2ef6f99a452f41a285a4644e91a0aed2ecbd865ad50d0828d958092d1cf53"
    public static let fps = 30

    public static func folder(_ projectDir: String, _ id: String) -> String { projectDir + "/graphics/" + id }

    private static func safeChild(_ root: URL, _ relative: String) -> URL? {
        let parts = relative.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.allSatisfy({ !$0.isEmpty && !$0.hasPrefix(".") && !$0.contains("\\") }),
              !relative.contains("\0") else { return nil }
        let child = root.appendingPathComponent(relative).standardizedFileURL
        guard child.path.hasPrefix(root.path + "/"),
              child.resolvingSymlinksInPath().path == child.path else { return nil }
        return child
    }

    public static func checkedFolder(_ projectDir: String, _ id: String) throws -> String {
        let root = URL(fileURLWithPath: projectDir, isDirectory: true).resolvingSymlinksInPath()
        guard id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }),
              let graphics = safeChild(root, "graphics"), let dir = safeChild(graphics, id) else {
            throw EngineError.other("The graphics workspace is outside the project.")
        }
        return dir.path
    }

    public static func graphicFile(_ projectDir: String, id: String, relative: String) -> URL? {
        guard let dir = try? checkedFolder(projectDir, id),
              let file = safeChild(URL(fileURLWithPath: dir, isDirectory: true), relative),
              (try? file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true,
              (try? FileManager.default.attributesOfItem(atPath: file.path)[.referenceCount] as? NSNumber)?.intValue == 1 else {
            return nil
        }
        return file
    }

    private static func validateWorkspaceFiles(_ dir: String) throws {
        let root = URL(fileURLWithPath: dir, isDirectory: true)
        let fm = FileManager.default
        guard fm.fileExists(atPath: dir) else { return }
        var traversalError: Error?
        let keys: Set<URLResourceKey> = [.isSymbolicLinkKey, .isDirectoryKey, .isRegularFileKey]
        guard let files = fm.enumerator(at: root, includingPropertiesForKeys: Array(keys), errorHandler: { _, error in
            traversalError = error
            return false
        }) else { throw EngineError.other("The graphics workspace cannot be checked.") }
        for case let file as URL in files {
            let values = try file.resourceValues(forKeys: keys)
            guard values.isSymbolicLink != true, values.isDirectory == true || values.isRegularFile == true else {
                throw EngineError.other("The graphics workspace contains a link or special file.")
            }
            if values.isRegularFile == true,
               (try fm.attributesOfItem(atPath: file.path)[.referenceCount] as? NSNumber)?.intValue != 1 {
                throw EngineError.other("The graphics workspace contains a shared file.")
            }
        }
        if let traversalError { throw traversalError }
    }

    // Treat the app-managed Git repository as data. Read only the core keys Git
    // init writes, and run with hooks, global configuration and signing disabled.
    private static func graphicGit(_ git: String, _ args: [String], dir: String) throws -> ShellResult {
        let fm = FileManager.default
        let gitDir = dir + "/.git"
        let config = gitDir + "/config"
        if args.first != "init" {
            guard (try fm.attributesOfItem(atPath: gitDir)[.type] as? FileAttributeType) == .typeDirectory,
                  !(fm.fileExists(atPath: gitDir + "/config.worktree") || fm.fileExists(atPath: gitDir + "/commondir")),
                  let configBytes = fm.contents(atPath: config), configBytes.count < 16_384,
                  let contents = String(data: configBytes, encoding: .utf8) else {
                throw EngineError.other("Unrecognized graphics version history.")
            }
            let keys = Set(["repositoryformatversion", "filemode", "bare", "logallrefupdates", "ignorecase", "precomposeunicode"])
            var inCore = false
            for line in contents.components(separatedBy: .newlines) {
                let text = line.trimmingCharacters(in: .whitespaces).lowercased()
                if text.isEmpty { continue }
                if text == "[core]" { inCore = true; continue }
                let values = text.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                guard inCore, values.count == 2, keys.contains(values[0]),
                      (values[0] == "repositoryformatversion" ? values[1] == "0" : ["true", "false"].contains(values[1])) else {
                    throw EngineError.other("The graphics history contains unsupported Git settings.")
                }
            }
        }
        let env = ["GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
                   "GIT_ATTR_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0"]
        let rules = ["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false",
                     "-c", "core.attributesFile=/dev/null", "-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false",
                     "-c", "maintenance.auto=false", "-c", "gc.auto=0"]
        let r = try run(git, rules + ["--git-dir=" + gitDir, "--work-tree=" + dir] + args,
                        timeout: 60, cwd: dir, environment: env)
        guard r.status == 0 else { throw EngineError.toolFailed("graphics history", r.status, r.stderr) }
        return r
    }

    private static func runHyperframes(_ npx: String, _ args: [String], isolated: URL, timeout: TimeInterval) throws -> ShellResult {
        // npm may prefer a project's node_modules or read its .npmrc. Keep
        // dependency resolution out of the composition folder.
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let env = ["HOME": home, "HYPERFRAMES_CONFIG_DIR": isolated.appendingPathComponent("hyperframes-config").path,
                   "HYPERFRAMES_CHROME_SANDBOX": "1", "HYPERFRAMES_NO_PREVIEW_DISCOVERY": "1",
                   "HYPERFRAMES_NO_TELEMETRY": "1"]
        let npm = ["--yes", "--ignore-scripts", "--userconfig=" + isolated.appendingPathComponent("npmrc").path,
                   "--globalconfig=/dev/null", "--registry=https://registry.npmjs.org/", "--package=" + hyperframes,
                   "--", "hyperframes"]
        return try run(npx, npm + args, timeout: timeout, cwd: isolated.path, environment: env)
    }

    private static func isolatedHyperframes<T>(_ operation: (URL) throws -> T) throws -> T {
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appendingPathComponent("boe-hyperframes-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        defer { try? fm.removeItem(at: dir) }
        return try operation(dir)
    }

    private static func scaffold(_ npx: String, dir: String) throws {
        try isolatedHyperframes { isolated in
            let name = URL(fileURLWithPath: dir).lastPathComponent
            let r = try runHyperframes(npx, ["init", name, "--skip-skills", "--non-interactive"], isolated: isolated, timeout: 300)
            let source = isolated.appendingPathComponent(name, isDirectory: true)
            let dest = URL(fileURLWithPath: dir, isDirectory: true)
            let fm = FileManager.default
            guard r.status == 0, fm.fileExists(atPath: source.appendingPathComponent("index.html").path) else {
                throw EngineError.toolFailed("hyperframes init", r.status, r.stderr + r.stdout)
            }
            if !fm.fileExists(atPath: dir) {
                try fm.moveItem(at: source, to: dest)
            } else {
                let files = try fm.contentsOfDirectory(at: source, includingPropertiesForKeys: nil)
                for file in files {
                    let out = dest.appendingPathComponent(file.lastPathComponent)
                    if !fm.fileExists(atPath: out.path) { try fm.moveItem(at: file, to: out) }
                }
            }
            try validateWorkspaceFiles(dir)
        }
    }

    private static func checkComposition(_ npx: String, dir: String) throws -> ShellResult {
        try validateWorkspaceFiles(dir)
        // Runtime checks already run inside the design worker's sandbox.
        // Host-side lint reads the markup without launching its page scripts.
        return try isolatedHyperframes { isolated in
            try runHyperframes(npx, ["lint", dir, "--json"], isolated: isolated, timeout: 600)
        }
    }

    /// Designs a new graphic or makes the pending change to it. Returns the graphic with its new version.
    /// `progress` gets short plain-English steps ("Reviewing it over the footage").
    public static func design(_ g0: Graphic, project: Project, analyses: [String: MediaAnalysis], projectDir: String,
                           progress: @escaping (String) -> Void) async throws -> Graphic {
        // A few designers work at once; the rest wait their turn.
        progress("Waiting for a free designer")
        await designers.enter()
        defer { Task { await designers.leave() } }
        var g = g0
        let dir = try checkedFolder(projectDir, g.id)
        try validateWorkspaceFiles(dir)
        // Finished before a crash or a hang but never recorded: take the render instead of designing again.
        if let done = adopt(g0, project: project, analyses: analyses, projectDir: projectDir) { return done }
        let fm = FileManager.default
        guard let start = project.timelineTime(asset: g.anchorAsset, source: g.anchorSource) else {
            throw EngineError.other("The moment this graphic is pinned to has been cut out of the edit")
        }
        let npx = try Tools.require("npx")
        let git = try Tools.require("git")
        let size = project.graphicSize
        let dur = (min(g.duration, project.duration - start) * Double(fps)).rounded() / Double(fps)

        // 1. The folder: a HyperFrames project under git, one tag per rendered version.
        progress("Setting up")
        if !fm.fileExists(atPath: dir + "/.git") {
            try fm.createDirectory(atPath: (dir as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
            if !fm.fileExists(atPath: dir + "/index.html") {
                try scaffold(npx, dir: dir)
            }
            try "reference/\nreview/\nrenders/\n.hyperframes/\nnode_modules/\n".write(toFile: dir + "/.gitignore", atomically: true, encoding: .utf8)
            _ = try graphicGit(git, ["init", "-q", "--template="], dir: dir)
            _ = try graphicGit(git, ["add", "-A"], dir: dir)
            _ = try graphicGit(git, ["-c", "user.name=Bang On Pro", "-c", "user.email=editor@localhost", "commit", "-q", "-m", "scaffold"], dir: dir)
        } else if g.version > 0 {
            // Start from the version the edit uses now (an undo may have stepped back), dropping any half-made attempt.
            _ = try graphicGit(git, ["checkout", "-q", "v\(g.version)", "--", "."], dir: dir)
            try validateWorkspaceFiles(dir)
            _ = try graphicGit(git, ["clean", "-fdq"], dir: dir)
        }
        for f in g.files ?? [] where fm.fileExists(atPath: f) {
            try? fm.createDirectory(atPath: dir + "/assets", withIntermediateDirectories: true)
            let dest = dir + "/assets/" + (f as NSString).lastPathComponent
            if !fm.fileExists(atPath: dest) { try? fm.copyItem(atPath: f, toPath: dest) }
        }
        if let logo = project.brand.logo, fm.fileExists(atPath: logo) {
            try? fm.createDirectory(atPath: dir + "/assets", withIntermediateDirectories: true)
            let dest = dir + "/assets/" + (logo as NSString).lastPathComponent
            if !fm.fileExists(atPath: dest) { try? fm.copyItem(atPath: logo, toPath: dest) }
        }

        // 2. What the designer looks at: the footage under the graphic and what is being said.
        progress("Pulling the footage underneath")
        try fm.createDirectory(atPath: dir + "/reference", withIntermediateDirectories: true)
        try fm.createDirectory(atPath: dir + "/renders", withIntermediateDirectories: true)
        try await exportFootage(project, start: start, duration: dur, to: dir + "/reference/footage.mp4")
        let ffmpeg = try Tools.require("ffmpeg")
        for (i, f) in [0.1, 0.5, 0.9].enumerated() {
            _ = try run(ffmpeg, ["-v", "error", "-y", "-ss", String(format: "%.3f", dur * f), "-i", dir + "/reference/footage.mp4",
                                 "-frames:v", "1", "-q:v", "3", dir + "/reference/frame-\(i + 1).jpg"], timeout: 60)
        }
        // Frames of the reference video the editor wants to match.
        for (i, f) in (project.reference?.frames ?? []).enumerated() where fm.fileExists(atPath: f) {
            let dest = dir + "/reference/style-\(i + 1).jpg"
            try? fm.removeItem(atPath: dest)
            try? fm.copyItem(atPath: f, toPath: dest)
        }
        for (i, e) in (project.reference?.entrances ?? []).enumerated() {
            guard let strip = e.strip, fm.fileExists(atPath: strip) else { continue }
            let dest = dir + "/reference/motion-\(i + 1).jpg"
            try? fm.removeItem(atPath: dest)
            try? fm.copyItem(atPath: strip, toPath: dest)
        }
        let speech = spoken(project, analyses, from: start, duration: dur)
        let words = wordTimes(project, analyses, from: start, duration: dur)
        if let d = try? JSONSerialization.data(withJSONObject: words.map { ["start": ($0.0 * 1000).rounded() / 1000, "end": ($0.1 * 1000).rounded() / 1000, "word": $0.2] },
                                               options: [.prettyPrinted]) {
            try d.write(to: URL(fileURLWithPath: dir + "/reference/words.json"))
        }
        try brief(g, project: project, size: size, duration: dur, speech: speech).write(toFile: dir + "/brief.md", atomically: true, encoding: .utf8)
        try reviewScript(size: size, duration: dur).write(toFile: dir + "/review.sh", atomically: true, encoding: .utf8)
        // A first design starts from the house library when an earlier graphic fits (quicker, and keeps the style).
        if g.version == 0, g.pending == nil {
            let picks = GraphicLibrary.copy(GraphicLibrary.pick(for: g.label + " " + g.brief), into: dir + "/reference/library")
            var extra = picks.isEmpty ? "" : GraphicLibrary.note(picks)
            extra += Shotcraft.prepare(for: g.label + " " + g.brief, into: dir + "/reference")
            extra += neighbours(of: g.id, project: project, start: start, duration: dur)
            if g.layout == "card" { extra += Self.cardNote }
            if !extra.isEmpty, let h = FileHandle(forWritingAtPath: dir + "/brief.md") {
                h.seekToEndOfFile()
                h.write(Data(extra.utf8)); try? h.close()
            }
        }

        // 3. The design agent.
        g.status = .designing
        progress(g.version == 0 ? "Designing" : "Making the change")
        var note = try agent(dir: dir, task: g.pending, progress: progress)

        // 4. Gate: the HyperFrames check must pass; one more agent pass to fix what it finds.
        progress("Checking")
        var check = try checkComposition(npx, dir: dir)
        if check.status != 0 {
            progress("Fixing what the check found")
            note = try agent(dir: dir, task: "HyperFrames lint still fails. Fix every error, then review again:\n\(String(check.stdout.prefix(6000)))",
                             progress: progress)
            check = try checkComposition(npx, dir: dir)
        }

        // 4b. Motion gate: no bouncy, springy eases unless the brief asks for them.
        let wanted = g.brief + " " + (g.pending ?? "") + " " + g.revisions.joined(separator: " ")
        let eases = Motion.bouncyEases(in: dir, brief: wanted)
        if !eases.isEmpty {
            progress("Smoothing the motion")
            note = try agent(dir: dir, task: "The motion is bouncy (\(eases.joined(separator: ", "))). Replace every bouncy, springy or overshooting ease with smooth ones (power2/power3/expo .out for entrances, .inOut for moves, .in for exits), keep the timing and the look, and check again.", progress: progress)
        }

        // 5. The render, with transparency, at full quality.
        g.status = .rendering
        progress("Rendering")
        let version = (latestTag(git, dir) ?? 0) + 1
        let movie = dir + "/renders/v\(version).mov"
        try render(npx, dir: dir, to: movie, duration: dur)
        // Measured too: something that grows past its size and snaps back reads as a bounce whatever the code says.
        let pops = Motion.wantsBounce.contains(where: { wanted.lowercased().contains($0) }) ? [] : Motion.overshoots(Motion.alphaTrack(movie))
        if !pops.isEmpty {
            progress("Smoothing the motion")
            note = try agent(dir: dir, task: "Measured on the render: it \(pops.joined(separator: "; ")). Make every entrance settle smoothly into place with no overshoot (smooth ease-out, no scale past 100%), keep everything else, and check again.", progress: progress)
            progress("Rendering")
            try render(npx, dir: dir, to: movie, duration: dur)
        }
        progress("Compressing")
        await lighten(movie)
        g.fullFrame = await isFullFrame(movie)

        // 6. Keep this version.
        try validateWorkspaceFiles(dir)
        _ = try graphicGit(git, ["add", "-A"], dir: dir)
        _ = try graphicGit(git, ["-c", "user.name=Bang On Pro", "-c", "user.email=editor@localhost", "commit", "-q", "--allow-empty",
                                 "-m", "v\(version): " + String((g.pending ?? g.brief).prefix(200))], dir: dir)
        _ = try graphicGit(git, ["tag", "-f", "v\(version)"], dir: dir)

        if let p = g.pending { g.revisions.append(p) }
        g.pending = nil
        g.version = version
        g.movie = movie
        g.duration = dur
        g.status = .ready
        g.message = note + (check.status == 0 ? "" : " (HyperFrames check still has warnings)")
        g.speechKey = speechKey(project, analyses, from: start, duration: dur)
        return g
    }

    static func render(_ npx: String, dir: String, to movie: String, duration: Double) throws {
        try validateWorkspaceFiles(dir)
        let fm = FileManager.default
        let base = URL(fileURLWithPath: dir, isDirectory: true)
        let destination = URL(fileURLWithPath: movie)
        guard let output = safeChild(base, "renders/" + destination.lastPathComponent), output.path == destination.path else {
            throw EngineError.other("The graphics render destination is outside its workspace.")
        }
        try fm.createDirectory(at: output.deletingLastPathComponent(), withIntermediateDirectories: true)
        let staged = output.deletingLastPathComponent().appendingPathComponent("render-\(UUID().uuidString).mov")
        defer { try? fm.removeItem(at: staged) }
        fillMissingAssets(dir)
        let r = try isolatedHyperframes { isolated in
            try runHyperframes(npx, ["render", dir, "--format", "mov", "--quality", "delivery", "--fps", "\(fps)",
                                    "--refuse-outside-files", "-o", staged.path, "--quiet"], isolated: isolated, timeout: 1800)
        }
        guard r.status == 0, fm.fileExists(atPath: staged.path) else {
            throw EngineError.toolFailed("hyperframes render", r.status, String((r.stderr + r.stdout).suffix(2000)))
        }
        try validateWorkspaceFiles(dir)
        try verify(staged.path, duration: duration)
        if fm.fileExists(atPath: output.path) {
            _ = try fm.replaceItemAt(output, withItemAt: staged)
        } else {
            try fm.moveItem(at: staged, to: output)
        }
    }

    /// Files the graphic's pages point at in assets/ but that aren't there (a designer that named a clip and
    /// never copied it): found by name in the project (its broll folder, the graphic's own files, the project
    /// folder) and copied in, so the render doesn't fail with "source missing". Returns what was copied.
    @discardableResult
    public static func fillMissingAssets(_ dir: String) -> [String] {
        let fm = FileManager.default
        let folder = URL(fileURLWithPath: dir, isDirectory: true)
        let project = folder.deletingLastPathComponent().deletingLastPathComponent().resolvingSymlinksInPath()
        guard let checked = try? checkedFolder(project.path, folder.lastPathComponent),
              checked == folder.resolvingSymlinksInPath().path else { return [] }
        let graphic = URL(fileURLWithPath: checked, isDirectory: true)
        guard let assets = safeChild(graphic, "assets") else { return [] }
        var wanted = Set<String>()
        let re = try! NSRegularExpression(pattern: #"(?:\.\./|\./)?assets/([^"'\)\s?#]+)"#)
        for page in files(project.path, folder.lastPathComponent) {
            guard let s = try? String(contentsOfFile: page, encoding: .utf8) else { continue }
            for m in re.matches(in: s, range: NSRange(s.startIndex..., in: s)) {
                if let r = Range(m.range(at: 1), in: s) { wanted.insert(String(s[r]).removingPercentEncoding ?? String(s[r])) }
            }
        }
        var copied: [String] = []
        for name in wanted.sorted() {
            guard let dest = safeChild(assets, name), !fm.fileExists(atPath: dest.path) else { continue }
            let base = dest.lastPathComponent
            let places = [safeChild(project, "broll"), project, safeChild(project, "sfx")].compactMap { $0 }
            guard let src = places.compactMap({ safeChild($0, base) }).first(where: {
                (try? $0.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true
            }) else { continue }
            try? fm.createDirectory(at: dest.deletingLastPathComponent(), withIntermediateDirectories: true)
            if (try? fm.copyItem(at: src, to: dest)) != nil { copied.append(base) }
        }
        return copied
    }

    /// Renders the folder as it is now (after text or colour changes made by hand) as a new version.
    public static func rerender(_ g0: Graphic, projectDir: String, progress: @escaping (String) -> Void = { _ in }) async throws -> Graphic {
        var g = g0
        let dir = try checkedFolder(projectDir, g.id)
        let npx = try Tools.require("npx"), git = try Tools.require("git")
        await designers.enter()
        defer { Task { await designers.leave() } }
        try validateWorkspaceFiles(dir)
        progress("Rendering")
        let version = (latestTag(git, dir) ?? 0) + 1
        let movie = dir + "/renders/v\(version).mov"
        try render(npx, dir: dir, to: movie, duration: g.duration)
        await lighten(movie)
        g.fullFrame = await isFullFrame(movie)
        try validateWorkspaceFiles(dir)
        _ = try graphicGit(git, ["add", "-A"], dir: dir)
        _ = try graphicGit(git, ["-c", "user.name=Bang On Pro", "-c", "user.email=editor@localhost", "commit", "-q", "--allow-empty", "-m", "v\(version): changed by hand"], dir: dir)
        _ = try graphicGit(git, ["tag", "-f", "v\(version)"], dir: dir)
        g.version = version; g.movie = movie; g.needsRender = nil; g.status = .ready
        return g
    }

    // MARK: Instant changes (no designer)

    /// The words a graphic shows, as written in its files (text between tags, scripts and styles left out).
    public static func texts(_ projectDir: String, _ id: String) -> [String] {
        var out: [String] = []
        for f in files(projectDir, id) {
            guard let s = try? String(contentsOfFile: f, encoding: .utf8) else { continue }
            var body = s.replacingOccurrences(of: "(?s)<script.*?</script>|<style.*?</style>|<!--.*?-->", with: "", options: .regularExpression)
            // Words the designer split into one span per letter: offered whole, by their label.
            for (label, range) in splitWords(body).reversed() {
                if !out.contains(label) { out.append(label) }
                body = (body as NSString).replacingCharacters(in: range, with: "")
            }
            let re = try! NSRegularExpression(pattern: ">([^<>]*[A-Za-z0-9][^<>]*)<")
            for m in re.matches(in: body, range: NSRange(body.startIndex..., in: body)) {
                let t = (body as NSString).substring(with: m.range(at: 1)).trimmingCharacters(in: .whitespacesAndNewlines)
                if !t.isEmpty, t.count < 120, !out.contains(t) { out.append(t) }
            }
        }
        return out
    }

    /// The colours a graphic uses (#RRGGBB), most used first.
    public static func colors(_ projectDir: String, _ id: String) -> [String] {
        var count: [String: Int] = [:]
        let re = try! NSRegularExpression(pattern: "#[0-9a-fA-F]{6}\\b")
        for f in files(projectDir, id) {
            guard let s = try? String(contentsOfFile: f, encoding: .utf8) else { continue }
            for m in re.matches(in: s, range: NSRange(s.startIndex..., in: s)) { count[(s as NSString).substring(with: m.range).uppercased(), default: 0] += 1 }
        }
        return count.sorted { $0.value > $1.value }.map(\.key)
    }

    /// Replaces a shown text or a colour everywhere in the graphic's files. True if anything changed.
    @discardableResult
    public static func replace(_ projectDir: String, _ id: String, text old: String, with new: String) -> Bool {
        guard !old.isEmpty, old != new else { return false }
        let isColor = old.range(of: "^#[0-9a-fA-F]{6}$", options: .regularExpression) != nil
        var changed = false
        for f in files(projectDir, id) {
            guard var s = try? String(contentsOfFile: f, encoding: .utf8) else { continue }
            let before = s
            if isColor {
                s = s.replacingOccurrences(of: old, with: new, options: .caseInsensitive)
            } else {
                // Only shown text: between tags, and in data-var-text values.
                let esc = NSRegularExpression.escapedPattern(for: old)
                s = s.replacingOccurrences(of: ">(\\s*)\(esc)(\\s*)<", with: ">$1\(NSRegularExpression.escapedTemplate(for: new))$2<", options: .regularExpression)
                // Composition variables' defaults (data-var-text elements show these, not their own text).
                let jsonOld = old.replacingOccurrences(of: "\"", with: "\\\""), jsonNew = new.replacingOccurrences(of: "\"", with: "\\\"")
                s = s.replacingOccurrences(of: "\"default\":\"\(jsonOld)\"", with: "\"default\":\"\(jsonNew)\"")
                // A word split into letter spans: rebuild the letters, keeping their classes.
                for (label, range) in splitWords(s).reversed() where label == old {
                    s = (s as NSString).replacingCharacters(in: range, with: rebuildLetters((s as NSString).substring(with: range), old: old, new: new))
                }
            }
            if s != before { try? s.write(toFile: f, atomically: true, encoding: .utf8); changed = true }
        }
        return changed
    }

    /// Elements with an aria-label whose content is letter spans, e.g. <div aria-label="WORK HARD"><span class="l">W</span>…</div>.
    static func splitWords(_ s: String) -> [(String, NSRange)] {
        let re = try! NSRegularExpression(pattern: "(?s)<(\\w+)[^>]*aria-label=\"([^\"]+)\"[^>]*>((?:\\s*<span[^>]*>[^<]?</span\\s*>)+)\\s*</\\1>")
        return re.matches(in: s, range: NSRange(s.startIndex..., in: s)).map { ((s as NSString).substring(with: $0.range(at: 2)), $0.range) }
    }

    static func rebuildLetters(_ element: String, old: String, new: String) -> String {
        let ns = element as NSString
        func cls(_ pattern: String) -> String? {
            guard let m = try! NSRegularExpression(pattern: pattern).firstMatch(in: element, range: NSRange(location: 0, length: ns.length)) else { return nil }
            return ns.substring(with: m.range(at: 1))
        }
        let letter = cls("<span([^>]*)>[^<\\s]</span") ?? ""
        let space = cls("<span([^>]*)></span").map { "<span\($0)></span>" } ?? "<span\(letter)> </span>"
        let esc: (Character) -> String = { c in c == "<" ? "&lt;" : c == ">" ? "&gt;" : c == "&" ? "&amp;" : String(c) }
        let spans = new.map { c in c == " " ? space : "<span\(letter)>\(esc(c))</span>" }.joined()
        let open = ns.substring(to: ns.range(of: ">").location + 1).replacingOccurrences(of: "aria-label=\"\(old)\"", with: "aria-label=\"\(new.replacingOccurrences(of: "\"", with: "&quot;"))\"")
        let close = ns.substring(from: ns.range(of: "</", options: .backwards).location)
        return open + spans + close
    }

    static func files(_ projectDir: String, _ id: String) -> [String] {
        guard let dir = try? checkedFolder(projectDir, id) else { return [] }
        let base = URL(fileURLWithPath: dir, isDirectory: true)
        var out = ["index.html"]
        if let compositions = safeChild(base, "compositions"),
           let subs = try? FileManager.default.contentsOfDirectory(atPath: compositions.path) {
            out += subs.filter { $0.hasSuffix(".html") }.sorted().map { "compositions/" + $0 }
        }
        return out.compactMap { graphicFile(projectDir, id: id, relative: $0)?.path }
    }

    /// Uses the approved runtime bundled by make-app.sh or previously fetched by the pinned CLI.
    public static func runtimeScript() -> String? {
        if let bundled = Bundle.main.path(forResource: "hyperframe.runtime.iife", ofType: "js"), verifiedRuntime(bundled) {
            return bundled
        }
        let cache = NSHomeDirectory() + "/.npm/_npx"
        let dirs = (try? FileManager.default.contentsOfDirectory(atPath: cache)) ?? []
        return dirs.sorted().lazy.map { cache + "/" + $0 + "/node_modules/hyperframes/dist/hyperframe.runtime.iife.js" }
            .first(where: verifiedRuntime)
    }

    private static func verifiedRuntime(_ path: String) -> Bool {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe) else { return false }
        let hash = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        return hash == runtimeSHA256
    }

    // MARK: The agent

    /// Runs the selected AI design agent (Antigravity, Claude, or ChatGPT) in the graphic's folder.
    static func agent(dir: String, task: String?, progress: @escaping (String) -> Void) throws -> String {
        let prompt = """
        You are the motion designer inside Bang On Pro, a video editor. Read brief.md in this folder first: it \
        says what to make, how long, at what size, what is being said underneath and when, and the house style.
        \(task.map { "\nTHE EDITOR NOW ASKS FOR THIS CHANGE to the existing graphic (keep everything else as it is):\n\($0)\n" } ?? "\nMake it from scratch: design it yourself for this moment (the motion recipes brief.md points to are fine to follow); no generic stock-template look.\n")
        Build it as a HyperFrames composition in this folder (index.html; sub-compositions and registry blocks are fine). \
        Use the /hyperframes skill for the contract and the work loop, its overlays and motion references, and \
        /hyperframes-registry before hand-building a named effect. Run every CLI command as `npx --yes \(hyperframes) …`.

        HARD RULES
        - Transparent: html, body and #root have a transparent background. Only what the brief needs is drawn; \
        the editor's footage plays underneath. A full-frame opaque card only if the brief asks for one.
        - Exactly the size, length and frame rate in brief.md (root data-width, data-height, data-duration; 30 fps).
        - No audio, no video. Never reference anything in reference/ from the composition: it is for your eyes only.
        - Fonts: bundled ones by name, any other through @font-face to a file in assets/fonts/.
        - Keep text inside title-safe, readable at phone size, and off faces unless the brief wants it over them.

        MOTION (this editor's house rule; the editor rejected bouncy graphics as childish)
        - Smooth and premium: power2/power3/expo/sine eases (.out to enter, .inOut to move, .in to leave). NO back, \
        elastic, bounce, wiggle or any overshoot, no scale past 100%, unless the brief explicitly asks for bounce.
        - Unhurried: entrances and exits 0.4–0.8 s, small staggers (0.03–0.08 s), and let it hold still and readable.
        - Fewer, deliberate moves beat lots of little ones. Clean type, generous spacing.
        - If reference/motion-N.jpg strips exist, they show a reference's entrances frame by frame (left to right, top \
        to bottom, 1/15 s apart): copy that motion — the distance, speed and how it settles.

        LOOP: write → `npx --yes \(hyperframes) lint` → `npx --yes \(hyperframes) check --json` until clean → \
        `bash review.sh` → Read review/sheet.jpg (your graphic over the real footage at six moments, times printed) → \
        fix anything unreadable, clipped, badly timed against the speech, off-brief or simply not good enough. \
        The sheet only shows six moments, so also look at every entrance, word landing and exit up close with \
        `npx --yes \(hyperframes) snapshot --at <t1,t2,…>` (several frames 1/30 s apart through each move): no letters or \
        words may touch or overlap each other on ANY frame unless the design means it, nothing may pop or vanish for \
        one frame, and exits must be as clean as entrances. Work fast: review once, and a second time only if something is broken. Don't run preview or render yourself (review.sh renders a draft).
        End with ONE line saying what you made.
        """
        return try AIProvider.runDesignAgent(prompt: prompt, dir: dir, hyperframes: hyperframes, timeout: 1800, progress: progress)
    }

    // MARK: Inputs for the designer

    static func brief(_ g: Graphic, project p: Project, size: CGSize, duration: Double, speech: String) -> String {
        var s = """
        # Graphic brief

        **Size** \(Int(size.width))×\(Int(size.height)) · **Length** \(String(format: "%.2f", duration)) s · **30 fps** · transparent background

        ## What to make
        \(g.brief)

        """
        if !g.revisions.isEmpty {
            s += "\n## Changes already made, in order\n" + g.revisions.enumerated().map { "\($0.offset + 1). \($0.element)" }.joined(separator: "\n") + "\n"
        }
        if let p = g.pending { s += "\n## The change asked for now\n\(p)\n" }
        if g.captions {
            s += """

            ## These are CAPTIONS
            Show every spoken word, in time with the speech, for the whole length, in the style above. Every word with \
            its exact start and end (seconds from the start) is in reference/words.json — build the caption groups from \
            that file's data (2–4 words or one short line per group, never more than two lines), each group on screen \
            from its first word's start to its last word's end; highlight the word being said if the style calls for it. \
            Keep them in title-safe, clear of faces, and readable on a phone. Spell words as written there. \
            Every group sits in ONE fixed position with ONE alignment (centred horizontally, same baseline) for the whole \
            video unless the brief asks otherwise: captions that jump left and right look broken. Check several groups \
            far apart in time with snapshot --at to confirm they line up.

            """
        }
        s += """

        ## What is said underneath (seconds from the start of this graphic)
        \(speech.isEmpty ? "(nothing — no one speaks here)" : speech)

        ## The footage underneath
        reference/frame-1.jpg, frame-2.jpg, frame-3.jpg are stills at 10%, 50% and 90% of the graphic; \
        reference/footage.mp4 is the whole stretch. Design for this picture: where the people, faces and empty space are.

        ## House style
        \(p.brand.isEmpty ? "None set: design what suits this video and the brief." : p.brand.summary)
        \(p.brand.logo.map { "The logo is in assets/\(($0 as NSString).lastPathComponent)." } ?? "")
        \((g.files ?? []).isEmpty ? "" : "Footage for this graphic, already in assets/ (use it with <video src=\"assets/NAME\" muted playsinline>, in this order): " + (g.files ?? []).map { ($0 as NSString).lastPathComponent }.joined(separator: ", ") + ".")
        """
        // What else is on screen meanwhile, so graphics don't pile on top of each other.
        if let me = p.timelineTime(asset: g.anchorAsset, source: g.anchorSource) {
            let others = p.placedGraphics.filter { $0.graphic.id != g.id && $0.start < me + duration && $0.start + $0.graphic.duration > me }
            if !others.isEmpty {
                s += "\n\n## Also on screen at the same time (keep clear of them)\n" + others.map { o in
                    o.graphic.captions
                        ? String(format: "- Captions (%.1f–%.1f s from this graphic's start): they own the bottom third of the frame; stay out of it.", o.start - me, o.start - me + o.graphic.duration)
                        : String(format: "- “%@” (%.1f–%.1f s from this graphic's start): %@", o.graphic.label, o.start - me, o.start - me + o.graphic.duration, String(o.graphic.brief.prefix(160)))
                }.joined(separator: "\n")
            }
        }
        if let r = p.reference, !r.frames.isEmpty {
            s += """


            ## Reference video to match
            reference/style-1.jpg … style-\(r.frames.count).jpg are frames of "\(r.name)", the video the editor wants this \
            to look like.
            """
            if p.brand.isEmpty || p.brand.isFromReference {
                s += """
                 Study its captions and graphics closely (typeface weight, case, outline, colours, sizes, \
                placement, how busy it is) and match that style, unless the brief asks for something else.
                \(r.designBrief)
                """
            } else {
                s += """
                 The editor has their own house style (above): it wins wherever the two differ. Take from the \
                reference only its restraint, pacing and how much is on screen at once; don't copy its fonts, colours, \
                textures or kinds of graphic.
                Reference look, for context: \(r.summary.prefix(400))
                """
            }
            if let ents = r.entrances, !ents.isEmpty {
                s += "\n\nHow its on-screen text moves (measured at 30 fps; strips in reference/motion-N.jpg):\n"
                    + ents.enumerated().map { "- motion-\($0.offset + 1): " + $0.element.summary }.joined(separator: "\n")
            }
        }
        return s
    }

    /// Every word under the graphic: (start, end, text) in seconds from the graphic's start.
    static func wordTimes(_ p: Project, _ an: [String: MediaAnalysis], from start: Double, duration: Double) -> [(Double, Double, String)] {
        StoryWords(p, an).entries.compactMap { e in
            guard let t = p.timelineTime(asset: e.assetId, source: e.word.start) else { return nil }
            let end = p.wordEnd(asset: e.assetId, start: e.word.start, end: e.word.end) ?? t + 0.2
            let rel = t - start
            guard rel >= -0.05, rel < duration else { return nil }
            return (max(0, rel), min(duration, end - start), e.word.text)
        }.sorted { $0.0 < $1.0 }
    }

    /// A fingerprint of the words under a graphic and their timing (to 1/20 s).
    public static func speechKey(_ p: Project, _ an: [String: MediaAnalysis], from start: Double, duration: Double) -> String {
        wordTimes(p, an, from: start, duration: duration).map { String(format: "%.0f:%@", $0.0 * 20, $0.2) }.joined(separator: " ")
    }

    /// Graphics whose words have changed since they were designed (the edit moved under them).
    public static func stale(_ p: Project, _ an: [String: MediaAnalysis]) -> Set<String> {
        Set(p.placedGraphics.compactMap { g, start in
            guard g.status == .ready, let key = g.speechKey else { return nil }
            return speechKey(p, an, from: start, duration: g.duration) == key ? nil : g.id
        })
    }

    /// The words under the graphic with their times from its start, a line per phrase.
    static func spoken(_ p: Project, _ an: [String: MediaAnalysis], from start: Double, duration: Double) -> String {
        var lines: [String] = [], cur: [String] = [], curT: Double?, last = -1.0
        for e in StoryWords(p, an).entries {
            guard let t = p.timelineTime(asset: e.assetId, source: e.word.start) else { continue }
            let rel = t - start
            guard rel >= -0.05, rel < duration else { continue }
            if let c = curT, rel - last > 0.6 || cur.count >= 12 {
                lines.append(String(format: "%5.2f  ", c) + cur.joined(separator: " ")); cur = []; curT = nil
            }
            if curT == nil { curT = max(0, rel) }
            cur.append(e.word.text); last = rel
        }
        if let c = curT { lines.append(String(format: "%5.2f  ", c) + cur.joined(separator: " ")) }
        return lines.joined(separator: "\n")
    }

    static func reviewScript(size: CGSize, duration: Double) -> String {
        let w = size.width >= size.height ? 1280 : 720, h = size.width >= size.height ? 720 : 1280
        let times = (0..<6).map { String(format: "%.2f", duration * (Double($0) + 0.5) / 6) }
        let frames = (0..<6).map { "eq(n\\,\(Int((duration * (Double($0) + 0.5) / 6 * Double(fps)).rounded())))" }.joined(separator: "+")
        return """
        #!/bin/bash
        # Renders a draft and lays it over the real footage at six moments → review/sheet.jpg
        set -e
        cd "$(dirname "$0")"
        mkdir -p review
        rm -f review/*.jpg
        npx --yes \(hyperframes) render --format mov --quality draft --fps \(fps) -o review/draft.mov --quiet
        # One pass, both streams on the same 30 fps clock, so every picked frame is exact.
        ffmpeg -v error -y -i reference/footage.mp4 -i review/draft.mov -filter_complex \\
          "[0:v]fps=\(fps),scale=\(w):\(h)[b];[1:v]fps=\(fps),scale=\(w):\(h)[g];[b][g]overlay=format=auto:shortest=1,select='\(frames)'" \\
          -fps_mode passthrough -q:v 3 review/at-%d.jpg
        i=0
        for t in \(times.joined(separator: " ")); do i=$((i+1)); echo "review/at-$i.jpg = ${t}s"; done
        ffmpeg -v error -y -i review/at-%d.jpg -vf "tile=\(w > h ? "3x2" : "6x1")" -frames:v 1 -q:v 3 review/sheet.jpg
        echo "Contact sheet: review/sheet.jpg (left to right, top to bottom)"
        """
    }

    /// The edit under the graphic, without any graphics, small and quick.
    static func exportFootage(_ project: Project, start: Double, duration: Double, to path: String) async throws {
        var p = project
        p.graphics = []
        let built = try await CompositionBuilder.build(p)
        try? FileManager.default.removeItem(atPath: path)
        try await ExportQueue.run {
            guard let s = AVAssetExportSession(asset: built.composition, presetName: AVAssetExportPreset1280x720) else {
                throw EngineError.other("Can't export the reference footage")
            }
            s.videoComposition = built.videoComposition
            s.audioMix = built.audioMix
            s.outputURL = URL(fileURLWithPath: path)
            s.outputFileType = .mp4
            // Never past the composition's last frame: AVFoundation waits forever for frames that don't exist.
            let end = min(start + duration, built.composition.duration.seconds - built.frameDuration.seconds)
            s.timeRange = CMTimeRange(start: CMTime(seconds: start, preferredTimescale: 60000), end: CMTime(seconds: max(start + 0.1, end), preferredTimescale: 60000))
            return s
        }
        withExtendedLifetime(built.sources) {}
    }

    /// The render must have transparency, the right length, and something visible in it.
    static func verify(_ movie: String, duration: Double) throws {
        let probe = try Tools.require("ffprobe"), ffmpeg = try Tools.require("ffmpeg")
        let r = try run(probe, ["-v", "error", "-protocol_whitelist", "file", "-select_streams", "V:0",
                                "-show_entries", "stream=pix_fmt:format=duration", "-of", "default=nw=1", movie], timeout: 20)
        guard r.status == 0, r.stderr.isEmpty, r.stdout.contains("yuva"),
              let d = r.stdout.split(separator: "\n").first(where: { $0.hasPrefix("duration=") }).flatMap({ Double($0.dropFirst(9)) }),
              d.isFinite, d > 0, abs(d - duration) <= 0.15 else {
            throw EngineError.other("The render did not contain a valid transparent video at the requested duration.")
        }
        // Average alpha over the whole graphic: zero means nothing was drawn.
        let a = try run(ffmpeg, ["-nostdin", "-v", "error", "-xerror", "-err_detect", "explode", "-protocol_whitelist", "file", "-i", movie,
                                  "-vf", "fps=4,alphaextract,scale=64:-1,signalstats,metadata=print:key=lavfi.signalstats.YMAX:file=-", "-f", "null", "-"], timeout: 300)
        let maxes = a.stdout.split(separator: "\n").filter { $0.contains("YMAX") }.compactMap { $0.split(separator: "=").last.flatMap { Double($0) } }
        guard a.status == 0, a.stderr.isEmpty, let peak = maxes.max(), peak >= 8 else {
            throw EngineError.other("The graphics render could not be decoded or contains no visible frames.")
        }
    }

    /// Re-encodes a ProRes 4444 render as HEVC with alpha (~10× smaller; AVFoundation plays and composites it).
    /// Kept only if the alpha survives; otherwise the ProRes stays.
    static func lighten(_ movie: String) async {
        let src = AVURLAsset(url: URL(fileURLWithPath: movie))
        let tmp = (movie as NSString).deletingPathExtension + ".hevc.mov"
        do {
            try await ExportQueue.run(stall: 60, retries: 0) {
                guard let ex = AVAssetExportSession(asset: src, presetName: AVAssetExportPresetHEVCHighestQualityWithAlpha) else {
                    throw EngineError.other("no HEVC alpha")
                }
                ex.outputURL = URL(fileURLWithPath: tmp)
                ex.outputFileType = .mov
                return ex
            }
        } catch { try? FileManager.default.removeItem(atPath: tmp); return }
        guard await hasAlpha(tmp, reference: movie) else { try? FileManager.default.removeItem(atPath: tmp); return }
        _ = try? FileManager.default.replaceItemAt(URL(fileURLWithPath: movie), withItemAt: URL(fileURLWithPath: tmp))
    }

    /// True when a movie decodes with real transparency where the reference has it (checked at its busiest frame).
    static func alphaStats(_ p: String, at t: Double) async -> (min: UInt8, max: UInt8)? {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: URL(fileURLWithPath: p)))
        gen.requestedTimeToleranceBefore = .zero; gen.requestedTimeToleranceAfter = .zero
        guard let img = try? await gen.image(at: CMTime(seconds: t, preferredTimescale: 600)).image else { return nil }
        let w = 160, h = max(1, Int(Double(img.height) / Double(img.width) * 160))
        var buf = [UInt8](repeating: 0, count: w * h * 4)
        guard let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.clear(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
        var lo: UInt8 = 255, hi: UInt8 = 0
        for i in stride(from: 3, to: buf.count, by: 4) { lo = min(lo, buf[i]); hi = max(hi, buf[i]) }
        return (lo, hi)
    }

    /// Opaque over the whole picture in the middle of the graphic: a full-screen card, not an overlay.
    public static func isFullFrame(_ movie: String) async -> Bool {
        let d = (try? await AVURLAsset(url: URL(fileURLWithPath: movie)).load(.duration).seconds) ?? 0
        guard d > 0, let a = await alphaStats(movie, at: d * 0.5) else { return false }
        return a.min > 200
    }

    static let cardNote = """

    ## Layout: full-screen explainer card
    This graphic fills the WHOLE frame with an opaque background (no transparency anywhere): the editor shrinks the \
    speaker into a rounded box at the right edge (x 70–96%, y 25–75% of the frame) on top of it while it is up, so \
    keep that area free of content. Build it as a clean explainer card: a soft off-white or brand background, one large \
    raised card on the left two-thirds with a bold headline and a small grey subline, then the content (price chips, a \
    big number, a short chart, steps joined by arrows, a progress track) revealed in time with the words, one accent \
    colour. Smooth eases, everything settled and readable for at least a second.

    """

    /// Other graphics on screen while this one plays, and where (measured from their renders), so two never sit on
    /// top of each other.
    static func neighbours(of id: String, project: Project, start: Double, duration: Double) -> String {
        var lines: [String] = []
        for (o, s0) in project.placedGraphics where o.id != id && o.status == .ready {
            let a = max(start, s0), b = min(start + duration, s0 + o.duration)
            guard b - a > 0.05, let m = o.movie, FileManager.default.fileExists(atPath: m) else { continue }
            let seen = Motion.alphaTrack(m, fps: 10).filter { $0.area > 0 && $0.t >= a - s0 && $0.t <= b - s0 }
            guard !seen.isEmpty else { continue }
            let x0 = seen.map { $0.cx - $0.w / 2 }.min()!, x1 = seen.map { $0.cx + $0.w / 2 }.max()!
            let y0 = seen.map { $0.cy - $0.h / 2 }.min()!, y1 = seen.map { $0.cy + $0.h / 2 }.max()!
            lines.append(String(format: "- “%@” is on screen from %.2f s to %.2f s of this graphic, covering x %.0f–%.0f%%, y %.0f–%.0f%% of the frame (from the top left)%@.",
                                o.label, a - start, b - start, x0 * 100, x1 * 100, y0 * 100, y1 * 100, o.fullFrame == true ? " — a full-screen card" : ""))
        }
        guard !lines.isEmpty else { return "" }
        return "\n## Other graphics at the same time\nKeep clear of these areas while they are up (place this graphic elsewhere, or let it enter after they leave):\n" + lines.joined(separator: "\n") + "\n"
    }

    /// Measures graphics made before full-screen cards were recognised; nil when nothing changed.
    public static func measureFullFrames(_ p0: Project) async -> Project? {
        var p = p0, changed = false
        for i in p.graphics.indices where p.graphics[i].fullFrame == nil {
            guard let m = p.graphics[i].movie, FileManager.default.fileExists(atPath: m) else { continue }
            p.graphics[i].fullFrame = await isFullFrame(m); changed = true
        }
        return changed ? p : nil
    }

    static func hasAlpha(_ path: String, reference: String) async -> Bool {
        let d = (try? await AVURLAsset(url: URL(fileURLWithPath: reference)).load(.duration).seconds) ?? 0
        for f in [0.5, 0.3, 0.7] {
            guard let r = await alphaStats(reference, at: d * f), r.max > 40 else { continue }   // something drawn here
            guard let x = await alphaStats(path, at: d * f) else { return false }
            return x.min < 20 && x.max > 40                                                   // clear background, visible drawing
        }
        return false
    }

    /// A version newer than the graphic knows about, tagged and rendered: the work was done, only the record was lost.
    public static func adopt(_ g0: Graphic, project: Project, analyses: [String: MediaAnalysis], projectDir: String) -> Graphic? {
        guard let dir = try? checkedFolder(projectDir, g0.id),
              (try? validateWorkspaceFiles(dir)) != nil else { return nil }
        guard let git = Tools.find("git"), let v = latestTag(git, dir), v > g0.version,
              FileManager.default.fileExists(atPath: dir + "/renders/v\(v).mov"),
              let start = project.timelineTime(asset: g0.anchorAsset, source: g0.anchorSource) else { return nil }
        var g = g0
        if let p = g.pending { g.revisions.append(p) }
        g.pending = nil
        g.version = v
        g.movie = dir + "/renders/v\(v).mov"
        g.status = .ready
        g.message = (g.message.map { $0 + " " } ?? "") + "(Recovered: it finished before the app could record it.)"
        g.speechKey = speechKey(project, analyses, from: start, duration: g.duration)
        return g
    }

    static func latestTag(_ git: String, _ dir: String) -> Int? {
        guard let r = try? graphicGit(git, ["tag", "-l", "v*"], dir: dir) else { return nil }
        return r.stdout.split(separator: "\n").compactMap { Int($0.dropFirst()) }.max()
    }

    /// Steps back to an earlier rendered version (no new design).
    public static func versions(_ projectDir: String, _ id: String) -> [Int] {
        guard let dir = try? checkedFolder(projectDir, id), (try? validateWorkspaceFiles(dir)) != nil,
              let git = Tools.find("git"), let r = try? graphicGit(git, ["tag", "-l", "v*"], dir: dir) else { return [] }
        return r.stdout.split(separator: "\n").compactMap { Int($0.dropFirst()) }.sorted()
    }
}

/// Runs a tool and hands each line of its output to `onLine` as it arrives.
@discardableResult
public func runStreaming(_ tool: String, _ args: [String], stdin: String? = nil, timeout: TimeInterval = 0, cwd: String? = nil,
                         environment: [String: String]? = nil,
                         onLine: @escaping (String) -> Void) throws -> ShellResult {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = args
    if let cwd { p.currentDirectoryURL = URL(fileURLWithPath: cwd) }
    var env = environment ?? ProcessInfo.processInfo.environment
    env["PATH"] = (Tools.searchDirs + env["PATH", default: ""].split(separator: ":").map(String.init)).joined(separator: ":")
    p.environment = env
    let outPipe = Pipe(), errPipe = Pipe(), inPipe = Pipe()
    p.standardOutput = outPipe; p.standardError = errPipe
    p.standardInput = stdin == nil ? FileHandle.nullDevice : inPipe
    let lock = NSLock()
    var buffer = Data(), all = Data(), errData = Data()
    let done = DispatchSemaphore(value: 0)
    outPipe.fileHandleForReading.readabilityHandler = { h in
        let d = h.availableData
        if d.isEmpty { h.readabilityHandler = nil; done.signal(); return }
        lock.lock(); buffer.append(d); all.append(d)
        var lines: [String] = []
        while let i = buffer.firstIndex(of: 10) {
            lines.append(String(decoding: buffer[buffer.startIndex..<i], as: UTF8.self))
            buffer.removeSubrange(buffer.startIndex...i)
        }
        lock.unlock()
        lines.forEach(onLine)
    }
    DispatchQueue.global().async { errData = errPipe.fileHandleForReading.readDataToEndOfFile() }
    try p.run()
    if let stdin {
        inPipe.fileHandleForWriting.write(Data(stdin.utf8))
        try? inPipe.fileHandleForWriting.close()
    }
    let deadline = timeout > 0 ? Date().addingTimeInterval(timeout) : .distantFuture
    while p.isRunning && Date() < deadline { Thread.sleep(forTimeInterval: 0.1) }
    if p.isRunning { p.terminate(); Thread.sleep(forTimeInterval: 0.5); if p.isRunning { kill(p.processIdentifier, SIGKILL) } }
    p.waitUntilExit()
    _ = done.wait(timeout: .now() + 2)
    lock.lock(); defer { lock.unlock() }
    if !buffer.isEmpty { onLine(String(decoding: buffer, as: UTF8.self)) }
    return ShellResult(status: p.terminationStatus, stdout: String(decoding: all, as: UTF8.self), stderr: String(decoding: errData, as: UTF8.self))
}


/// The house library of finished graphics (the "motion graphics library"): every graphic the designer finishes is
/// kept as an editable template, and a new design starts from the closest ones instead of from nothing.
public enum GraphicLibrary {
    public static var folder: String { NSHomeDirectory() + "/Library/Application Support/BangOnEditor/Graphics Library" }

    struct Meta: Codable { var label: String; var brief: String; var fullFrame: Bool? }

    static func slug(_ s: String) -> String {
        let w = s.lowercased().split { !$0.isLetter && !$0.isNumber }.prefix(6).joined(separator: "-")
        return w.isEmpty ? "graphic" : w
    }

    /// The graphics the editor kept in an exported edit go into the library (a graphic that was redone or
    /// deleted never got that far, so the library only grows with work that made the cut).
    public static func keep(_ p: Project, projectDir: String) {
        for g in p.graphics where g.status == .ready && g.movie != nil && g.captions == false {
            save(dir: GraphicStudio.folder(projectDir, g.id), graphic: g)
        }
    }

    /// Keeps the graphic's source (HTML, compositions, small assets), not its renders or the footage under it.
    public static func save(dir: String, graphic g: Graphic, root: String = folder) {
        let fm = FileManager.default
        guard g.captions == false, fm.fileExists(atPath: dir + "/index.html") else { return }
        let dest = root + "/" + slug(g.label) + "-" + String(g.id.suffix(6))
        try? fm.removeItem(atPath: dest)
        guard (try? fm.createDirectory(atPath: dest, withIntermediateDirectories: true)) != nil else { return }
        for name in (try? fm.contentsOfDirectory(atPath: dir)) ?? [] {
            if ["reference", "review", "renders", ".hyperframes", "node_modules", ".git", "review.sh", "brief.md"].contains(name) { continue }
            let src = dir + "/" + name
            if name == "assets" {
                try? fm.createDirectory(atPath: dest + "/assets", withIntermediateDirectories: true)
                for a in (try? fm.contentsOfDirectory(atPath: src)) ?? [] {
                    let size = (try? fm.attributesOfItem(atPath: src + "/" + a)[.size] as? Int) ?? 0
                    if size < 8_000_000 { try? fm.copyItem(atPath: src + "/" + a, toPath: dest + "/assets/" + a) }
                }
            } else { try? fm.copyItem(atPath: src, toPath: dest + "/" + name) }
        }
        if let d = try? JSONEncoder().encode(Meta(label: g.label, brief: g.brief, fullFrame: g.fullFrame)) {
            try? d.write(to: URL(fileURLWithPath: dest + "/meta.json"))
        }
    }

    /// The templates that share the most words with the brief (at most n; none that share nothing).
    public static func pick(for brief: String, n: Int = 4, root: String = folder) -> [String] {
        let fm = FileManager.default
        func words(_ s: String) -> Set<String> { Set(s.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init).filter { $0.count > 3 }) }
        let want = words(brief)
        let scored: [(String, Int)] = ((try? fm.contentsOfDirectory(atPath: root)) ?? []).compactMap { name in
            let path = root + "/" + name
            guard let d = fm.contents(atPath: path + "/meta.json"), let m = try? JSONDecoder().decode(Meta.self, from: d) else { return nil }
            let k = want.intersection(words(m.label + " " + m.brief)).count
            return k > 0 ? (path, k) : nil
        }
        return scored.sorted { $0.1 > $1.1 || ($0.1 == $1.1 && $0.0 < $1.0) }.prefix(n).map(\.0)
    }

    /// Copies the picks next to the new design; returns their folder names.
    @discardableResult
    public static func copy(_ picks: [String], into dest: String) -> [String] {
        let fm = FileManager.default
        try? fm.removeItem(atPath: dest)
        guard !picks.isEmpty, (try? fm.createDirectory(atPath: dest, withIntermediateDirectories: true)) != nil else { return [] }
        return picks.compactMap { p in
            let name = (p as NSString).lastPathComponent
            return (try? fm.copyItem(atPath: p, toPath: dest + "/" + name)) != nil ? name : nil
        }
    }

    static func note(_ names: [String]) -> String {
        """

        ## House library
        reference/library/ holds finished graphics from earlier edits that the editor approved (\(names.joined(separator: ", "))), \
        each with meta.json saying what it was for. They are optional starting points, never a fixed layout: the brief and the \
        reference video's style always come first. If one already fits both, you may start from its files and change the words, \
        colours, timing and size to fit (quicker, and keeps the finish). Otherwise design from scratch as usual. Never copy its \
        old words or names into this graphic.

        """
    }
}


/// Shotcraft (Apache-2.0): 124 tuned motion "shot cards" (opening, typography, transitions, data, UI entrances,
/// camera, effects, outros), each a recipe with timing, easing and known pitfalls plus a Remotion reference demo,
/// and a rulebook distilled from real client rework. The designer reads the closest cards and ports their motion.
public enum Shotcraft {
    public static var folder: String { NSHomeDirectory() + "/Library/Application Support/BangOnEditor/Shotcraft" }

    public struct Card: Decodable { public var id: String; public var title: String; public var category: String; public var tags: [String]?; public var summary: String? }
    struct Catalog: Decodable { var cards: [Card] }

    public static func cards(root: String = folder) -> [Card] {
        guard let d = FileManager.default.contents(atPath: root + "/catalog.json"), let c = try? JSONDecoder().decode(Catalog.self, from: d) else { return [] }
        return c.cards
    }

    /// The cards sharing the most words with the brief (title and tags count double).
    public static func pick(for brief: String, n: Int = 3, root: String = folder) -> [Card] {
        func words(_ s: String) -> Set<String> {
            Set(s.lowercased().split { !$0.isLetter && !$0.isNumber }.map { w in w.hasSuffix("s") && w.count > 4 ? String(w.dropLast()) : String(w) }.filter { $0.count > 3 })
        }
        let want = words(brief)
        let scored = cards(root: root).map { c -> (Card, Int) in
            let head = words(c.title + " " + (c.tags ?? []).joined(separator: " ") + " " + c.id.replacingOccurrences(of: "-", with: " "))
            return (c, 2 * want.intersection(head).count + want.intersection(words(c.summary ?? "")).count)
        }.filter { $0.1 > 0 }
        return scored.sorted { $0.1 > $1.1 || ($0.1 == $1.1 && $0.0.id < $1.0.id) }.prefix(n).map(\.0)
    }

    /// Copies the picked cards (and their demos), the full card list and the rulebook next to the design;
    /// returns the brief section that tells the designer how to use them ("" when Shotcraft isn't installed).
    public static func prepare(for brief: String, into reference: String, root: String = folder) -> String {
        let fm = FileManager.default
        let all = cards(root: root)
        guard !all.isEmpty else { return "" }
        let dest = reference + "/shotcraft"
        try? fm.removeItem(atPath: dest)
        try? fm.createDirectory(atPath: dest + "/cards", withIntermediateDirectories: true)
        try? fm.copyItem(atPath: root + "/aesthetic-rules.md", toPath: dest + "/aesthetic-rules.md")
        let list = all.map { "- \($0.category)/\($0.id): \($0.title)" + (($0.summary).map { " — " + String($0.prefix(140)) } ?? "") }.joined(separator: "\n")
        try? list.write(toFile: dest + "/catalog.md", atomically: true, encoding: .utf8)
        let picks = pick(for: brief, root: root)
        for c in picks {
            try? fm.copyItem(atPath: root + "/shots/\(c.category)/\(c.id).md", toPath: dest + "/cards/\(c.id).md")
            if fm.fileExists(atPath: root + "/demos/\(c.category)/\(c.id)") {
                try? fm.copyItem(atPath: root + "/demos/\(c.category)/\(c.id)", toPath: dest + "/cards/\(c.id)-demo")
            }
        }
        return """

        ## Shotcraft motion cards (to keep the finish high)
        reference/shotcraft/ holds tuned motion recipes. cards/ has the closest ones to this brief \
        (\(picks.isEmpty ? "none matched by name" : picks.map(\.id).joined(separator: ", "))): each card gives the intent, the exact timing, easing and \
        staggers, a parameter table and known pitfalls, with a Remotion demo beside it (React, 30 fps, 1920×1080: port the \
        motion to GSAP in HyperFrames, never paste React). catalog.md lists all \(all.count) cards; any other card is at \
        \(root)/shots/<category>/<id>.md with its demo in \(root)/demos/<category>/<id>/. If a card fits this moment, follow \
        its recipe for the motion and adapt the look to the brief and the reference; if none fits, design from scratch. \
        Check the result against aesthetic-rules.md (key information holds still ≥1 s before it leaves; no linear motion; \
        no camera-level shake). The house rules still win: smooth eases with no bounce or overshoot, and never show the \
        Shotcraft logo, wordmark, name or its placeholder copy.

        """
    }
}
