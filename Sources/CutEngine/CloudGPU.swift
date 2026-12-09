import CoreGraphics
import Foundation

/// Higgsfield Cloud GPU exporter: turns a Bang On Pro timeline into an NVIDIA NVENC FFmpeg render bundle
/// and orchestrates on-demand GPU rental, media sync, remote render, download, and automatic GPU shutdown
/// via the connected Higgsfield MCP (`https://mcp.higgsfield.ai/mcp`).
public enum CloudGPU {

    public static let mcpURL = "https://mcp.higgsfield.ai/mcp"
    public static let apiKeysURL = "https://open.higgsfield.ai"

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
            let ext = (path as NSString).pathExtension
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

    // MARK: - Higgsfield MCP Orchestration (Claude Code / Antigravity / Codex)

    /// Picks a CLI on this Mac that can execute Higgsfield MCP tools (`claude` has `claude.ai Higgsfield` connected via OAuth).
    private static func mcpHostCLI() throws -> (provider: AIProvider, binary: String) {
        if let claude = Tools.find("claude") { return (.claude, claude) }
        if let agy = Tools.find("agy") { return (.antigravity, agy) }
        if let codex = Tools.find("codex") { return (.chatgpt, codex) }
        throw EngineError.other("No MCP-capable AI CLI found. Connect Higgsfield MCP (\(mcpURL)) in Claude Code, Antigravity, or Codex.")
    }

    /// Runs a tightly tool-scoped read-only or GPU-control prompt against Higgsfield MCP.
    private static func runMCPPrompt(_ prompt: String, allowedClaudeTools: [String], timeout: TimeInterval = 120,
                                     cwd: String = NSTemporaryDirectory()) throws -> String {
        let host = try mcpHostCLI()
        switch host.provider {
        case .claude:
            let r = try run(host.binary, ["-p", "--output-format", "text", "--allowedTools"] + allowedClaudeTools,
                            stdin: prompt, timeout: timeout, cwd: cwd)
            guard r.status == 0 else {
                throw EngineError.toolFailed("Higgsfield MCP", r.status, String((r.stderr + r.stdout).suffix(800)))
            }
            return r.stdout
        case .antigravity:
            let input = try AIProvider.encodeAntigravityInput(prompt)
            let r = try run(host.binary, ["--input-format", "stream-json", "--output-format", "stream-json",
                                          "--dangerously-skip-permissions", "--print-timeout", "\(max(30, Int(timeout)))s"],
                            stdin: input, timeout: timeout, cwd: cwd)
            if let parsed = AIProvider.parseAntigravityStream(r.stdout), parsed.status == "SUCCESS" {
                return parsed.response
            }
            throw EngineError.toolFailed("Higgsfield MCP (Antigravity)", r.status, String((r.stderr + r.stdout).suffix(800)))
        case .chatgpt, .auto:
            let out = NSTemporaryDirectory() + "boe_hf_\(UUID().uuidString).txt"
            defer { try? FileManager.default.removeItem(atPath: out) }
            let r = try run(host.binary, ["exec", "--skip-git-repo-check", "--sandbox", "workspace-write", "--approve-for-me", "-C", cwd, "-o", out, "-"],
                            stdin: prompt, timeout: timeout, cwd: cwd)
            guard r.status == 0 else {
                throw EngineError.toolFailed("Higgsfield MCP (Codex)", r.status, String((r.stderr + r.stdout).suffix(800)))
            }
            return (try? String(contentsOfFile: out, encoding: .utf8)) ?? r.stdout
        }
    }

    /// Free, read-only query of rentable Higgsfield GPUs and credit pricing (`gpu_list_gpus`).
    public static func listGPUs() throws -> [GPUOption] {
        let prompt = """
        Call the Higgsfield MCP tool `gpu_list_gpus` (read-only, free). Do NOT rent anything.
        Return ONLY valid JSON with this exact shape, no markdown or extra text:
        {"gpus":[{"gpuType":"<gpu_type>","creditsPerHour":<number>,"maxGPUs":<int>,"highDemand":<bool>,"contactSales":<bool>}]}
        """
        let raw = try runMCPPrompt(prompt, allowedClaudeTools: ["ToolSearch", "mcp__claude_ai_Higgsfield__gpu_list_gpus"], timeout: 90)
        return parseGPUList(raw)
    }

    /// Free, read-only query of currently running Higgsfield GPU rentals (`gpu_my(scope: "live")`).
    public static func listLiveRentals() throws -> [RentalSession] {
        let prompt = """
        Call the Higgsfield MCP tool `gpu_my` with `scope: "live"` (read-only, free). Do NOT start or stop anything.
        Return ONLY valid JSON with this exact shape, no markdown or extra text:
        {"rentals":[{"sessionID":"<uuid>","gpuType":"<string>","status":"<string>","creditsPerHour":<number or null>,"creditsSpent":<number or null>}]}
        """
        let raw = try runMCPPrompt(prompt, allowedClaudeTools: ["ToolSearch", "mcp__claude_ai_Higgsfield__gpu_my"], timeout: 90)
        return parseRentalList(raw)
    }

    /// Immediately stops a rented Higgsfield GPU box to halt billing (`gpu_rental_stop`).
    public static func stopRental(sessionID: String) throws {
        let prompt = """
        Call the Higgsfield MCP tool `gpu_rental_stop` with `session_id: "\(sessionID)"`.
        Reply with ONLY {"stopped":true} once stopped.
        """
        _ = try runMCPPrompt(prompt, allowedClaudeTools: ["ToolSearch", "mcp__claude_ai_Higgsfield__gpu_rental_stop"], timeout: 90)
    }

    /// Full seamless GPU export workflow:
    /// 1. Prepares the NVIDIA FFmpeg render bundle locally.
    /// 2. Rents the user-approved Higgsfield GPU (with `max_credits_per_hour`, `auto_pause_minutes`, and `idempotency_key`)
    ///    or reuses an existing live session.
    /// 3. Uploads only clips not already cached in `/workspace/bang-on-pro/<slug>/media/`.
    /// 4. Runs `render_gpu.sh` on the NVIDIA GPU and downloads the final rendered movie to `outputURL`.
    /// 5. Stops the GPU automatically if `settings.autoStopAfterExport` is true.
    public static func exportOnHiggsfield(project: Project, preset: Exporter.Preset, subtitles: [Captions.Cue],
                                          projectDir: String, outputPath: String, settings: ExportSettings,
                                          onSessionID: @escaping (String) -> Void = { _ in },
                                          progress: @escaping (String) -> Void) throws -> String {
        progress("Preparing NVIDIA GPU render bundle…")
        let bundleDir = projectDir + "/cloud-export"
        let bundle = try prepareBundle(project: project, preset: preset, subtitles: subtitles, bundleDir: bundleDir)
        let idempotencyKey = "bangonpro-export-\(UUID().uuidString)"

        let sessionInstruction: String
        if let reuse = settings.reuseSessionID, !reuse.isEmpty {
            sessionInstruction = "Reuse the already-running GPU rental with session_id \"\(reuse)\" (do NOT call gpu_rent)."
        } else {
            sessionInstruction = """
            The user has EXPLICITLY approved renting 1× GPU of type "\(settings.gpuType)" up to \(String(format: "%.2f", settings.maxCreditsPerHour)) credits/hour.
            Call `gpu_rent` ONCE with:
              - gpu_type: "\(settings.gpuType)"
              - max_credits_per_hour: \(String(format: "%.2f", settings.maxCreditsPerHour))
              - idempotency_key: "\(idempotencyKey)"
              - auto_pause_minutes: \(settings.autoPauseMinutes)
            Immediately print a line `SESSION_ID:<session_id>` as soon as you receive the session_id, then poll `gpu_rental` until status is "working".
            """
        }

        let stopInstruction = settings.autoStopAfterExport
            ? "CRITICAL: As soon as the rendered file is downloaded (OR if any step fails), ALWAYS call `gpu_rental_stop` on the session_id so billing stops immediately."
            : "Leave the GPU running after download (auto-pause is set to \(settings.autoPauseMinutes) minutes)."

        let fileListText = bundle.files.map { "- local: \($0.localPath)  ->  remote: \(bundle.remoteWorkspaceDir)/media/\($0.remoteName)" }.joined(separator: "\n")

        let prompt = """
        You are running a headless Higgsfield Cloud GPU video export for Bang On Pro.

        1. GPU SESSION:
        \(sessionInstruction)

        2. PREPARE REMOTE WORKSPACE:
        Use `gpu_rental_exec` to run `mkdir -p "\(bundle.remoteWorkspaceDir)/media"` and list which filenames already exist in `\(bundle.remoteWorkspaceDir)/media`.

        3. UPLOAD MISSING FILES:
        Upload `\(bundle.scriptPath)`, `\(bundle.bundleDir)/filtergraph.txt`, optional `\(bundle.bundleDir)/subtitles.srt` (if present), and any local media files below that are NOT already in `\(bundle.remoteWorkspaceDir)/media`:
        \(fileListText)
        Use Higgsfield `media_upload` + `curl -T <local> <upload_url>` + `media_confirm` to get download URLs, then download them into `\(bundle.remoteWorkspaceDir)` / `\(bundle.remoteWorkspaceDir)/media/` via `gpu_rental_exec` (`curl -fsSL`).

        4. RENDER ON GPU:
        Use `gpu_rental_exec` to launch:
        `nohup bash "\(bundle.remoteWorkspaceDir)/render_gpu.sh" > "\(bundle.remoteWorkspaceDir)/render.log" 2>&1 & echo $!`
        Poll `tail -n 20 "\(bundle.remoteWorkspaceDir)/render.log"` until `RENDER_COMPLETE:` appears (or an error occurs).

        5. DOWNLOAD RESULT TO MAC:
        Transfer `\(bundle.remoteWorkspaceDir)/\(bundle.outputFileName)` back to the Mac at:
        `\(outputPath)`
        (If the box can upload via a presigned URL or temporary file host, or Higgsfield artifact/media upload, pull it to `\(outputPath)` and verify the file exists and is non-empty.)

        6. SHUTDOWN:
        \(stopInstruction)

        End with ONE JSON line:
        {"ok":true,"sessionID":"<uuid>","outputPath":"\(outputPath)","creditsSpent":<number or null>,"note":"<short summary>"}
        """

        let allowed = [
            "ToolSearch",
            "mcp__claude_ai_Higgsfield__gpu_rent",
            "mcp__claude_ai_Higgsfield__gpu_rental",
            "mcp__claude_ai_Higgsfield__gpu_rental_exec",
            "mcp__claude_ai_Higgsfield__gpu_rental_stop",
            "mcp__claude_ai_Higgsfield__gpu_my",
            "mcp__claude_ai_Higgsfield__media_upload",
            "mcp__claude_ai_Higgsfield__media_confirm",
            "Bash(curl:*)",
            "Bash(ls:*)",
            "Bash(test:*)"
        ]

        let host = try mcpHostCLI()
        var finalText = ""
        var failed = false
        progress("Connecting to Higgsfield GPU (\(settings.gpuType))…")

        switch host.provider {
        case .claude:
            let r = try runStreaming(host.binary, ["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "acceptEdits",
                                                   "--allowedTools"] + allowed,
                                     stdin: prompt, timeout: 3600, cwd: bundleDir) { line in
                if let sid = extractSessionID(from: line) { onSessionID(sid) }
                guard let d = line.data(using: .utf8), let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any] else { return }
                if o["type"] as? String == "result" {
                    finalText = (o["result"] as? String) ?? ""
                    failed = (o["is_error"] as? Bool) ?? false
                    return
                }
                if o["type"] as? String == "assistant", let m = o["message"] as? [String: Any],
                   let content = m["content"] as? [[String: Any]] {
                    for c in content where c["type"] as? String == "tool_use" {
                        let name = c["name"] as? String ?? ""
                        if name.contains("gpu_rent") && !name.contains("exec") && !name.contains("stop") && !name.contains("rental") {
                            progress("Renting Higgsfield \(settings.gpuType) GPU…")
                        } else if name.contains("media_upload") {
                            progress("Uploading media to Higgsfield…")
                        } else if name.contains("gpu_rental_exec") {
                            progress("Rendering on NVIDIA GPU…")
                        } else if name.contains("gpu_rental_stop") {
                            progress("Stopping GPU (billing halted)…")
                        }
                    }
                }
            }
            if r.status != 0 || failed {
                throw EngineError.toolFailed("Higgsfield GPU Export", r.status, String((finalText.isEmpty ? r.stderr : finalText).suffix(1200)))
            }

        case .antigravity, .chatgpt, .auto:
            finalText = try runMCPPrompt(prompt, allowedClaudeTools: allowed, timeout: 3600, cwd: bundleDir)
            if let sid = extractSessionID(from: finalText) { onSessionID(sid) }
        }

        if let sid = extractSessionID(from: finalText) { onSessionID(sid) }
        return finalText.split(separator: "\n").last.map(String.init) ?? "GPU export finished"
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
