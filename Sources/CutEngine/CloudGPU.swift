import CoreGraphics
import Foundation

/// Higgsfield Cloud GPU exporter: turns a Bang On Pro timeline into an NVIDIA NVENC FFmpeg render bundle
/// for local inspection. Live Higgsfield operations are disabled in this release.
public enum CloudGPU {

    public static let mcpURL = "https://mcp.higgsfield.ai/mcp"
    public static let apiKeysURL = "https://open.higgsfield.ai"
    public static let liveUnavailable = "Live Higgsfield GPU rental and media upload are unavailable in this release. Use Movie export to render locally."

    // MARK: - Models

    public struct GPUOption: Codable, Equatable, Identifiable, Sendable {
        public var id: String { gpuType }
        public var gpuType: String
        public var creditsPerHour: Double
        public var maxGPUs: Int
        public var highDemand: Bool
        public var contactSales: Bool

        public init(gpuType: String, creditsPerHour: Double, maxGPUs: Int = 1, highDemand: Bool = false, contactSales: Bool = false) {
            self.gpuType = gpuType
            self.creditsPerHour = creditsPerHour
            self.maxGPUs = maxGPUs
            self.highDemand = highDemand
            self.contactSales = contactSales
        }

        public var label: String {
            let rate = creditsPerHour > 0 ? String(format: "%.1f cr/hr", creditsPerHour) : "see pricing"
            return "\(gpuType) (\(rate)\(highDemand ? ", high demand" : ""))"
        }
    }

    public struct RentalSession: Codable, Equatable, Identifiable, Sendable {
        public var id: String { sessionID }
        public var sessionID: String
        public var gpuType: String
        public var status: String
        public var creditsPerHour: Double?
        public var creditsSpent: Double?

        public init(sessionID: String, gpuType: String, status: String, creditsPerHour: Double? = nil, creditsSpent: Double? = nil) {
            self.sessionID = sessionID
            self.gpuType = gpuType
            self.status = status
            self.creditsPerHour = creditsPerHour
            self.creditsSpent = creditsSpent
        }
    }

    public struct MCPStatus: Equatable, Sendable {
        public var claudeConnected: Bool
        public var antigravityConfigured: Bool
        public var codexConfigured: Bool
        public var hasAny: Bool { claudeConnected || antigravityConfigured || codexConfigured }
    }

    public struct RenderFile: Codable, Equatable, Sendable {
        public var localPath: String
        public var remoteName: String
        public var bytes: Int64
    }

    public struct RenderBundle: Equatable, Sendable {
        public var bundleDir: String
        public var scriptPath: String
        public var manifestPath: String
        public var remoteWorkspaceDir: String
        public var outputFileName: String
        public var files: [RenderFile]
        public var totalBytes: Int64
        public var script: String
    }

    public struct ExportSettings: Codable, Equatable, Sendable {
        public var gpuType: String
        public var maxCreditsPerHour: Double
        public var autoPauseMinutes: Int
        public var autoStopAfterExport: Bool
        public var reuseSessionID: String?

        public init(gpuType: String = "L40S", maxCreditsPerHour: Double = 50, autoPauseMinutes: Int = 10,
                    autoStopAfterExport: Bool = true, reuseSessionID: String? = nil) {
            self.gpuType = gpuType
            self.maxCreditsPerHour = max(1, maxCreditsPerHour)
            self.autoPauseMinutes = min(120, max(5, autoPauseMinutes))
            self.autoStopAfterExport = autoStopAfterExport
            self.reuseSessionID = reuseSessionID
        }
    }

    // MARK: - Saved Preferences & Optional API Credentials

    private static let gpuTypeKey = "higgsfield.gpuType"
    private static let maxCreditsKey = "higgsfield.maxCreditsPerHour"
    private static let autoPauseKey = "higgsfield.autoPauseMinutes"
    private static let autoStopKey = "higgsfield.autoStopAfterExport"

    public static var savedSettings: ExportSettings {
        let ud = UserDefaults.standard
        let gpu = ud.string(forKey: gpuTypeKey).flatMap { $0.isEmpty ? nil : $0 } ?? "L40S"
        let maxCr = ud.object(forKey: maxCreditsKey) as? Double ?? 50
        let pause = ud.object(forKey: autoPauseKey) as? Int ?? 10
        let stop = ud.object(forKey: autoStopKey) as? Bool ?? true
        return ExportSettings(gpuType: gpu, maxCreditsPerHour: maxCr, autoPauseMinutes: pause, autoStopAfterExport: stop)
    }

    public static func saveSettings(_ s: ExportSettings) {
        let ud = UserDefaults.standard
        ud.set(s.gpuType, forKey: gpuTypeKey)
        ud.set(s.maxCreditsPerHour, forKey: maxCreditsKey)
        ud.set(min(120, max(5, s.autoPauseMinutes)), forKey: autoPauseKey)
        ud.set(s.autoStopAfterExport, forKey: autoStopKey)
    }

    public struct APICredentials: Codable, Equatable {
        public var keyID: String
        public var keySecret: String
    }

    private static var credentialsPath: String {
        let dir = NSHomeDirectory() + "/Library/Application Support/BangOnEditor"
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        return dir + "/higgsfield.json"
    }

    public static var apiCredentials: APICredentials? {
        if let id = ProcessInfo.processInfo.environment["HIGGSFIELD_API_KEY_ID"],
           let sec = ProcessInfo.processInfo.environment["HIGGSFIELD_API_KEY_SECRET"],
           !id.isEmpty, !sec.isEmpty {
            return APICredentials(keyID: id, keySecret: sec)
        }
        guard let d = FileManager.default.contents(atPath: credentialsPath),
              let c = try? JSONDecoder().decode(APICredentials.self, from: d),
              !c.keyID.isEmpty, !c.keySecret.isEmpty else { return nil }
        return c
    }

    public static func saveAPICredentials(keyID: String, keySecret: String) {
        let id = keyID.trimmingCharacters(in: .whitespacesAndNewlines)
        let sec = keySecret.trimmingCharacters(in: .whitespacesAndNewlines)
        if id.isEmpty || sec.isEmpty {
            try? FileManager.default.removeItem(atPath: credentialsPath)
            return
        }
        if let d = try? JSONEncoder().encode(APICredentials(keyID: id, keySecret: sec)) {
            FileManager.default.createFile(atPath: credentialsPath, contents: d, attributes: [.posixPermissions: 0o600])
        }
    }

    // MARK: - MCP Status Check (fast, local, zero network calls)

    public static func checkMCPStatus() -> MCPStatus {
        let home = NSHomeDirectory()
        let agyConfig = (try? String(contentsOfFile: home + "/.gemini/config/mcp_config.json", encoding: .utf8)) ?? ""
        let codexConfig = (try? String(contentsOfFile: home + "/.codex/config.toml", encoding: .utf8)) ?? ""
        let claudeConfig = (try? String(contentsOfFile: home + "/.claude.json", encoding: .utf8)) ?? ""
        let claudeHasBinary = Tools.find("claude") != nil
        // Claude's cloud connector (claude.ai Higgsfield) is available whenever claude CLI is signed in;
        // also check explicit mcp.higgsfield.ai entries.
        let claudeConnected = claudeHasBinary && (claudeConfig.contains("higgsfield") || FileManager.default.fileExists(atPath: home + "/.claude"))
        return MCPStatus(
            claudeConnected: claudeConnected,
            antigravityConfigured: agyConfig.contains("mcp.higgsfield.ai"),
            codexConfigured: codexConfig.contains("mcp.higgsfield.ai")
        )
    }

    // MARK: - Deterministic NVIDIA GPU FFmpeg Render Script Generator

    /// Builds a self-contained NVIDIA GPU (NVENC) FFmpeg render script + manifest for a project timeline.
    /// Pure/deterministic — writes `render_gpu.sh`, `manifest.json`, and optional `subtitles.srt` into `bundleDir`.
    public static func prepareBundle(project p: Project, preset: Exporter.Preset,
                                     subtitles: [Captions.Cue] = [], bundleDir: String) throws -> RenderBundle {
        let fm = FileManager.default
        try fm.createDirectory(atPath: bundleDir, withIntermediateDirectories: true)

        let slug = p.name.lowercased().map { $0.isLetter || $0.isNumber ? $0 : "-" }
            .reduce(into: "") { acc, ch in if ch != "-" || acc.last != "-" { acc.append(ch) } }
            .trimmingCharacters(in: CharacterSet(charactersIn: "-"))
        let safeSlug = slug.isEmpty ? "project" : String(slug.prefix(40))
        let remoteDir = "/workspace/bang-on-pro/\(safeSlug)"

        let first = p.storyOrder.first ?? p.media.first
        let size = p.graphicSize
        let width = max(2, Int(size.width.rounded()) & ~1)
        let height = max(2, Int(size.height.rounded()) & ~1)
        let fps = first?.fps ?? 30

        // Collect every unique source file needed by the edit.
        var fileMap: [String: RenderFile] = [:]
        var orderedFiles: [RenderFile] = []
        func registerFile(_ path: String, prefix: String) -> String {
            if let existing = fileMap[path] { return existing.remoteName }
            let ext = (path as NSString).pathExtension.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
            let cleanBase = ((path as NSString).lastPathComponent as NSString).deletingPathExtension
                .map { $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" ? $0 : "_" }
                .reduce(into: "") { $0.append($1) }
            let remoteName = "\(prefix)_\(orderedFiles.count + 1)_\(String(cleanBase.prefix(32))).\(ext.isEmpty ? "mp4" : ext)"
            let bytes = (try? fm.attributesOfItem(atPath: path)[.size] as? Int64) ?? 0
            let rf = RenderFile(localPath: path, remoteName: remoteName, bytes: bytes)
            fileMap[path] = rf
            orderedFiles.append(rf)
            return remoteName
        }

        // Write subtitles.srt if enabled.
        var srtName: String? = nil
        if p.subtitles != nil, !subtitles.isEmpty {
            let srtPath = bundleDir + "/subtitles.srt"
            try Captions.srt(subtitles).write(toFile: srtPath, atomically: true, encoding: .utf8)
            srtName = "subtitles.srt"
        }

        // LUT file if configured.
        var lutRemote: String? = nil
        if let lutPath = p.grade.lut, fm.fileExists(atPath: lutPath) {
            lutRemote = registerFile(lutPath, prefix: "lut")
        }

        // Build FFmpeg input list and filtergraph.
        var inputFiles: [String] = []
        var inputIndex: [String: Int] = [:]
        func inputFor(_ remoteName: String) -> Int {
            if let idx = inputIndex[remoteName] { return idx }
            let idx = inputFiles.count
            inputFiles.append("media/\(remoteName)")
            inputIndex[remoteName] = idx
            return idx
        }

        var filters: [String] = []
        var concatStreams: [String] = []
        var segIdx = 0
        let v1Muted = p.mutedTracks.contains("V1")
        let a1Muted = p.mutedTracks.contains("A1")

        // 1. V1 timeline clips + explicit V1 gaps (black + silence).
        for clip in p.clips {
            if clip.gap > 0.004 {
                let gDur = String(format: "%.6f", clip.gap)
                filters.append("color=c=black:s=\(width)x\(height):r=\(String(format: "%.3f", fps)):d=\(gDur)[gv\(segIdx)]")
                filters.append("anullsrc=r=48000:cl=stereo,atrim=duration=\(gDur),asetpts=PTS-STARTPTS[ga\(segIdx)]")
                concatStreams.append("[gv\(segIdx)][ga\(segIdx)]")
                segIdx += 1
            }
            guard let vAsset = p.asset(clip.videoAsset), let aAsset = p.asset(clip.assetId) else { continue }
            let vRemote = registerFile(vAsset.path, prefix: "v1")
            let aRemote = registerFile(aAsset.path, prefix: "a1")
            let vIn = inputFor(vRemote)
            let aIn = inputFor(aRemote)
            let vStart = String(format: "%.6f", max(0, clip.videoStart))
            let vEnd = String(format: "%.6f", max(0, clip.videoStart + clip.duration))
            let aStart = String(format: "%.6f", max(0, clip.srcIn))
            let aEnd = String(format: "%.6f", max(0, clip.srcOut))

            var vChain = "[\(vIn):v]trim=start=\(vStart):end=\(vEnd),setpts=PTS-STARTPTS"
            if v1Muted {
                vChain = "color=c=black:s=\(width)x\(height):r=\(String(format: "%.3f", fps)):d=\(String(format: "%.6f", clip.duration))"
            } else {
                vChain += ",scale=\(width):\(height):force_original_aspect_ratio=decrease,pad=\(width):\(height):(ow-iw)/2:(oh-ih)/2:black,setsar=1,fps=\(String(format: "%.3f", fps))"
                if let m = p.motion(of: clip) {
                    if m.flipH == true { vChain += ",hflip" }
                    if m.flipV == true { vChain += ",vflip" }
                }
            }
            filters.append("\(vChain)[v\(segIdx)]")

            let gainStr = a1Muted ? "0.0" : String(format: "%.1fdB", p.gainDb(of: clip))
            let aChain = "[\(aIn):a]atrim=start=\(aStart):end=\(aEnd),asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,volume=\(gainStr)"
            filters.append("\(aChain)[a\(segIdx)]")
            concatStreams.append("[v\(segIdx)][a\(segIdx)]")
            segIdx += 1
        }

        if concatStreams.isEmpty {
            throw EngineError.other("Timeline has no clips to export.")
        }

        filters.append("\(concatStreams.joined())concat=n=\(concatStreams.count):v=1:a=1[vmain][amain]")
        var currentV = "[vmain]"
        var overlayStep = 0

        // 2. B-roll overlays (V2–V5) sorted by track number so higher tracks sit on top.
        let placedOverlays = p.placedOverlays.sorted { $0.overlay.videoTrack < $1.overlay.videoTrack }
        for item in placedOverlays {
            let trackName = "V\(item.overlay.videoTrack)"
            guard !p.mutedTracks.contains(trackName), let asset = p.asset(item.overlay.assetId) else { continue }
            let remote = registerFile(asset.path, prefix: "broll")
            let idx = inputFor(remote)
            let t0 = String(format: "%.6f", item.start)
            let t1 = String(format: "%.6f", item.start + item.overlay.duration)
            let trimStart = String(format: "%.6f", max(0, item.overlay.srcIn))
            let trimEnd = String(format: "%.6f", max(0, item.overlay.srcOut))
            let ovTag = "ov\(overlayStep)"
            let outTag = "vov\(overlayStep)"
            filters.append("[\(idx):v]trim=start=\(trimStart):end=\(trimEnd),setpts=PTS-STARTPTS+\(t0)/TB,scale=\(width):\(height):force_original_aspect_ratio=increase,crop=\(width):\(height),setsar=1[\(ovTag)]")
            filters.append("\(currentV)[\(ovTag)]overlay=0:0:enable='between(t,\(t0),\(t1))':eof_action=pass[\(outTag)]")
            currentV = "[\(outTag)]"
            overlayStep += 1
        }

        // 3. Rendered motion graphics (.mov with alpha).
        if !p.mutedTracks.contains("GFX") {
            for item in p.placedGraphics {
                guard let moviePath = item.graphic.movie, fm.fileExists(atPath: moviePath) else { continue }
                let remote = registerFile(moviePath, prefix: "gfx")
                let idx = inputFor(remote)
                let t0 = String(format: "%.6f", item.start)
                let t1 = String(format: "%.6f", item.start + item.graphic.duration)
                let gTag = "gx\(overlayStep)"
                let outTag = "vgx\(overlayStep)"
                filters.append("[\(idx):v]setpts=PTS-STARTPTS+\(t0)/TB,scale=\(width):\(height)[\(gTag)]")
                filters.append("\(currentV)[\(gTag)]overlay=0:0:enable='between(t,\(t0),\(t1))':eof_action=pass[\(outTag)]")
                currentV = "[\(outTag)]"
                overlayStep += 1
            }
        }

        // 4. Global colour grade (exposure, contrast, saturation, LUT).
        var gradeOps: [String] = []
        if abs(p.grade.exposure) > 0.01 || abs(p.grade.contrast - 1) > 0.01 || abs(p.grade.saturation - 1) > 0.01 {
            let br = String(format: "%.3f", max(-1, min(1, p.grade.exposure * 0.2)))
            let ct = String(format: "%.3f", max(0.2, min(3, p.grade.contrast)))
            let st = String(format: "%.3f", max(0, min(3, p.grade.saturation)))
            gradeOps.append("eq=brightness=\(br):contrast=\(ct):saturation=\(st)")
        }
        if let lut = lutRemote {
            gradeOps.append("lut3d=file='media/\(lut)'")
        }
        if !gradeOps.isEmpty {
            let outTag = "vgrade"
            filters.append("\(currentV)\(gradeOps.joined(separator: ","))[\(outTag)]")
            currentV = "[\(outTag)]"
        }

        // 5. Burned-in subtitles.
        if let srt = srtName {
            let outTag = "vsub"
            filters.append("\(currentV)subtitles='\(srt)'[\(outTag)]")
            currentV = "[\(outTag)]"
        }

        // 6. Audio mix (A1 + placed music/SFX + optional EBU R128 loudness).
        var audioMixInputs = ["[amain]"]
        var sfxIdx = 0
        for item in p.placedSounds {
            let track = item.sound.kind == .music ? "A2" : "SFX"
            guard !p.mutedTracks.contains(track), fm.fileExists(atPath: item.sound.path) else { continue }
            let remote = registerFile(item.sound.path, prefix: "snd")
            let idx = inputFor(remote)
            let delayMs = max(0, Int((item.start * 1000).rounded()))
            let trimStart = String(format: "%.6f", max(0, item.sound.srcIn))
            let trimEnd = String(format: "%.6f", max(0, item.sound.srcIn + item.sound.duration))
            let gainDb = String(format: "%.1fdB", item.sound.gainDb)
            filters.append("[\(idx):a]atrim=start=\(trimStart):end=\(trimEnd),asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,volume=\(gainDb),adelay=\(delayMs)|\(delayMs)[snd\(sfxIdx)]")
            audioMixInputs.append("[snd\(sfxIdx)]")
            sfxIdx += 1
        }
        var currentA = "[amain]"
        if audioMixInputs.count > 1 {
            filters.append("\(audioMixInputs.joined())amix=inputs=\(audioMixInputs.count):duration=first:normalize=0[amixout]")
            currentA = "[amixout]"
        }
        if let lufs = p.mix.loudness {
            filters.append("\(currentA)loudnorm=I=\(String(format: "%.1f", lufs)):TP=-1.5:LRA=11[aloud]")
            currentA = "[aloud]"
        }

        let isHEVC = preset == .hevcHigh
        let outExt = preset == .proResMaster ? "mov" : "mp4"
        let outFileName = "\(safeSlug)_gpu.\(outExt)"
        let filterScript = filters.joined(separator: ";\n")
        try filterScript.write(toFile: bundleDir + "/filtergraph.txt", atomically: true, encoding: .utf8)

        let inputFlags = inputFiles.map { "  -i \"\($0)\" \\" }.joined(separator: "\n")
        let nvencCodec = isHEVC ? "hevc_nvenc" : "h264_nvenc"
        let swCodec = preset == .proResMaster ? "prores_ks -profile:v 2" : (isHEVC ? "libx265" : "libx264")
        let videoEncodeBlock: String
        if preset == .proResMaster {
            videoEncodeBlock = """
            VIDEO_ARGS=(-c:v prores_ks -profile:v 2 -pix_fmt yuv422p10le)
            """
        } else {
            videoEncodeBlock = """
            if ffmpeg -hide_banner -encoders 2>/dev/null | grep -q "\(nvencCodec)"; then
              echo "Using NVIDIA GPU encoder: \(nvencCodec)"
              VIDEO_ARGS=(-c:v \(nvencCodec) -preset p5 -rc vbr -cq 19 -b:v 0 -pix_fmt yuv420p)
            else
              echo "NVENC unavailable, falling back to CPU encoder: \(swCodec)"
              VIDEO_ARGS=(-c:v \(swCodec) -preset fast -crf 19 -pix_fmt yuv420p)
            fi
            """
        }

        let script = """
        #!/usr/bin/env bash
        set -euo pipefail
        cd "$(dirname "$0")"
        if ! command -v ffmpeg >/dev/null 2>&1; then
          apt-get update -qq && apt-get install -y -qq ffmpeg >/dev/null
        fi
        \(videoEncodeBlock)
        echo "Starting Bang On Pro GPU render -> \(outFileName)"
        ffmpeg -y -hide_banner -loglevel warning -stats \\
        \(inputFlags)
          -filter_complex_script filtergraph.txt \\
          -map "\(currentV)" -map "\(currentA)" \\
          "${VIDEO_ARGS[@]}" \\
          -c:a aac -b:a 192k -movflags +faststart \\
          "\(outFileName)"
        echo "RENDER_COMPLETE:\(remoteDir)/\(outFileName)"
        """

        let scriptPath = bundleDir + "/render_gpu.sh"
        try script.write(toFile: scriptPath, atomically: true, encoding: .utf8)
        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: scriptPath)

        struct Manifest: Codable {
            var project: String
            var remoteWorkspaceDir: String
            var outputFileName: String
            var files: [RenderFile]
            var totalBytes: Int64
        }
        let totalBytes = orderedFiles.reduce(Int64(0)) { $0 + $1.bytes }
        let manifestPath = bundleDir + "/manifest.json"
        let enc = JSONEncoder(); enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        try enc.encode(Manifest(project: p.name, remoteWorkspaceDir: remoteDir, outputFileName: outFileName,
                                files: orderedFiles, totalBytes: totalBytes))
            .write(to: URL(fileURLWithPath: manifestPath))

        return RenderBundle(bundleDir: bundleDir, scriptPath: scriptPath, manifestPath: manifestPath,
                            remoteWorkspaceDir: remoteDir, outputFileName: outFileName,
                            files: orderedFiles, totalBytes: totalBytes, script: script)
    }

    // MARK: - Experimental Feature Gate

    private static let experimentalKey = "higgsfield.experimentalEnabled"

    /// Off by default. The opt-in enables local inspection of the generated render bundle.
    public static var experimentalEnabled: Bool {
        get { UserDefaults.standard.bool(forKey: experimentalKey) }
        set { UserDefaults.standard.set(newValue, forKey: experimentalKey) }
    }

    private static var liveUnavailableError: EngineError {
        .other(experimentalEnabled ? liveUnavailable : "Cloud GPU preview is experimental and turned off.")
    }

    public static func listGPUs() throws -> [GPUOption] { throw liveUnavailableError }

    public static func listLiveRentals() throws -> [RentalSession] { throw liveUnavailableError }

    public static func stopRental(sessionID: String) throws { throw liveUnavailableError }

    /// Rejects live dispatch before touching media or creating a billable session.
    public static func exportOnHiggsfield(project: Project, preset: Exporter.Preset, subtitles: [Captions.Cue],
                                          projectDir: String, outputPath: String, settings: ExportSettings,
                                          onSessionID: @escaping (String) -> Void = { _ in },
                                          progress: @escaping (String) -> Void) throws -> String {
        throw liveUnavailableError
    }

    // MARK: - Parsers (unit tested)

    public static func parseGPUList(_ raw: String) -> [GPUOption] {
        guard let a = raw.firstIndex(of: "{"), let b = raw.lastIndex(of: "}") else { return [] }
        struct Envelope: Decodable { var gpus: [GPUOption] }
        guard let env = try? JSONDecoder().decode(Envelope.self, from: Data(raw[a...b].utf8)) else { return [] }
        return env.gpus.filter { !$0.contactSales }
    }

    public static func parseRentalList(_ raw: String) -> [RentalSession] {
        guard let a = raw.firstIndex(of: "{"), let b = raw.lastIndex(of: "}") else { return [] }
        struct Envelope: Decodable { var rentals: [RentalSession] }
        guard let env = try? JSONDecoder().decode(Envelope.self, from: Data(raw[a...b].utf8)) else { return [] }
        return env.rentals
    }

    public static func extractSessionID(from text: String) -> String? {
        guard let range = text.range(of: #"SESSION_ID:([0-9a-fA-F-]{36})"#, options: .regularExpression) else { return nil }
        return String(text[range]).replacingOccurrences(of: "SESSION_ID:", with: "")
    }
}
