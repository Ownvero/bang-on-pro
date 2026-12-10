import Foundation

public enum EngineError: LocalizedError {
    case toolMissing(String)
    case toolFailed(String, Int32, String)
    case badMedia(String)
    case other(String)

    public var errorDescription: String? {
        switch self {
        case .toolMissing(let t): return "\(t) was not found. Install it with Homebrew (brew install \(t))."
        case .toolFailed(let t, let code, let err): return "\(t) failed (exit \(code)): \(err.suffix(400))"
        case .badMedia(let m): return m
        case .other(let m): return m
        }
    }
}

/// Finds command-line tools even when the app is launched from Finder (which gives it a bare PATH).
public enum Tools {
    static let searchDirs: [String] = {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return ["/opt/homebrew/bin", "/usr/local/bin", "\(home)/.local/bin", "\(home)/.antigravity/bin", "\(home)/.npm-global/bin", "/usr/bin", "/bin"]
    }()

    public static func find(_ name: String) -> String? {
        for d in searchDirs {
            let p = "\(d)/\(name)"
            if FileManager.default.isExecutableFile(atPath: p) { return p }
        }
        return nil
    }

    public static func require(_ name: String) throws -> String {
        guard let p = find(name) else { throw EngineError.toolMissing(name) }
        return p
    }

    public static var whisperModel: String? {
        let fm = FileManager.default
        let home = fm.homeDirectoryForCurrentUser.path
        var candidates: [String] = []
        if let env = ProcessInfo.processInfo.environment["BOE_WHISPER_MODEL"] { candidates.append(env) }
        candidates += [
            "\(home)/Library/Application Support/BangOnEditor/models/ggml-small.en.bin",
            "\(home)/.cache/hyperframes/whisper/models/ggml-small.en.bin",
            "\(home)/.cache/whisper/ggml-small.en.bin",
        ]
        if let found = candidates.first(where: { fm.fileExists(atPath: $0) }) { return found }
        // Any other Whisper model put in the app's models folder (large-v3-turbo, medium …).
        let dir = "\(home)/Library/Application Support/BangOnEditor/models"
        return (try? fm.contentsOfDirectory(atPath: dir))?.filter { $0.hasPrefix("ggml-") && $0.hasSuffix(".bin") }.sorted()
            .map { dir + "/" + $0 }.first { fm.fileExists(atPath: $0) }
    }

    public struct ToolCheck: Identifiable, Equatable {
        public var id: String { name }
        public var name: String
        public var required: Bool
        public var installed: Bool
        public var detail: String
        public var installHint: String
    }

    /// Checks external CLI dependencies so the UI can guide first-time users instead of failing mid-edit.
    public static func checkEnvironment() -> [ToolCheck] {
        let installedAI = AIProvider.concrete.filter(\.isInstalled)
        let aiDetail = installedAI.isEmpty
            ? "Install Antigravity (agy), Claude (claude), or ChatGPT (codex)"
            : "Ready: " + installedAI.map(\.displayName).joined(separator: ", ") + " (active: \(AIProvider.selected.displayName))"
        return [
            ToolCheck(name: "ffmpeg", required: true, installed: find("ffmpeg") != nil && find("ffprobe") != nil,
                      detail: "Video/audio probing, waveforms, proxies and loudness",
                      installHint: "brew install ffmpeg"),
            ToolCheck(name: "whisper-cli", required: true, installed: find("whisper-cli") != nil,
                      detail: "Local on-device speech transcription",
                      installHint: "brew install whisper-cpp"),
            ToolCheck(name: "Whisper model", required: true, installed: whisperModel != nil,
                      detail: "ggml-small.en.bin (or any ggml-*.bin) in ~/Library/Application Support/BangOnEditor/models/",
                      installHint: "Download ggml-small.en.bin from huggingface.co/ggerganov/whisper.cpp"),
            ToolCheck(name: "AI CLI (Antigravity, Claude, or ChatGPT)", required: true, installed: !installedAI.isEmpty,
                      detail: aiDetail,
                      installHint: "agy / claude / codex — see Settings › AI Provider"),
            ToolCheck(name: "Node / npx", required: false, installed: find("npx") != nil,
                      detail: "Optional: required for custom AI-designed HyperFrames motion graphics",
                      installHint: "brew install node"),
        ]
    }
}

public struct ShellResult {
    public var status: Int32
    public var stdout: String
    public var stderr: String
}

/// Runs a tool with arguments passed directly (no shell), with an optional time limit.
@discardableResult
public func run(_ tool: String, _ args: [String], stdin: String? = nil, timeout: TimeInterval = 0, cwd: String? = nil,
                environment: [String: String]? = nil) throws -> ShellResult {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = args
    if let cwd { p.currentDirectoryURL = URL(fileURLWithPath: cwd) }
    var env = environment ?? ProcessInfo.processInfo.environment
    env["PATH"] = (Tools.searchDirs + env["PATH", default: ""].split(separator: ":").map(String.init)).joined(separator: ":")
    p.environment = env

    let outPipe = Pipe(), errPipe = Pipe()
    p.standardOutput = outPipe
    p.standardError = errPipe
    let inPipe = Pipe()
    p.standardInput = stdin == nil ? FileHandle.nullDevice : inPipe

    // Read both pipes on background queues so a chatty tool can't block on a full pipe.
    var outData = Data(), errData = Data()
    let group = DispatchGroup()
    group.enter()
    DispatchQueue.global().async { outData = outPipe.fileHandleForReading.readDataToEndOfFile(); group.leave() }
    group.enter()
    DispatchQueue.global().async { errData = errPipe.fileHandleForReading.readDataToEndOfFile(); group.leave() }

    try p.run()
    if let stdin {
        inPipe.fileHandleForWriting.write(stdin.data(using: .utf8)!)
        try? inPipe.fileHandleForWriting.close()
    }
    if timeout > 0 {
        let deadline = Date().addingTimeInterval(timeout)
        while p.isRunning && Date() < deadline { Thread.sleep(forTimeInterval: 0.05) }
        if p.isRunning { p.terminate(); Thread.sleep(forTimeInterval: 0.3); if p.isRunning { kill(p.processIdentifier, SIGKILL) } }
    }
    p.waitUntilExit()
    group.wait()
    return ShellResult(status: p.terminationStatus,
                       stdout: String(decoding: outData, as: UTF8.self),
                       stderr: String(decoding: errData, as: UTF8.self))
}
