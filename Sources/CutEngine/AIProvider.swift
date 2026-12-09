import Foundation

/// Selectable AI backend powering Ask editing, flub detection, B-roll notes, style matching, and motion graphics.
/// Supports Google Antigravity (`agy`), Claude (`claude`), and ChatGPT (`codex`), plus an Auto fallback mode.
public enum AIProvider: String, CaseIterable, Codable, Identifiable, Sendable {
    case auto = "auto"
    case antigravity = "antigravity"
    case claude = "claude"
    case chatgpt = "chatgpt"

    public var id: String { rawValue }

    /// The concrete CLI-backed providers (excluding `.auto`).
    public static let concrete: [AIProvider] = [.antigravity, .claude, .chatgpt]

    public var displayName: String {
        switch self {
        case .auto: return "Auto"
        case .antigravity: return "Antigravity"
        case .claude: return "Claude"
        case .chatgpt: return "ChatGPT"
        }
    }

    public var shortSubtitle: String {
        switch self {
        case .auto: return "First installed CLI"
        case .antigravity: return "Google Antigravity (agy)"
        case .claude: return "Claude Code (claude)"
        case .chatgpt: return "OpenAI Codex (codex)"
        }
    }

    public var binaryName: String? {
        switch self {
        case .auto: return nil
        case .antigravity: return "agy"
        case .claude: return "claude"
        case .chatgpt: return "codex"
        }
    }

    public var installHint: String {
        switch self {
        case .auto: return "Install Antigravity (agy), Claude (claude), or ChatGPT (codex)"
        case .antigravity: return "curl -fsSL https://antigravity.google/cli/install.sh | bash"
        case .claude: return "npm install -g @anthropic-ai/claude-code && claude login"
        case .chatgpt: return "npm install -g @openai/codex && codex login"
        }
    }

    public var isInstalled: Bool {
        if self == .auto { return Self.concrete.contains(where: \.isInstalled) }
        guard let bin = binaryName else { return false }
        return Tools.find(bin) != nil
    }

    /// Parses user/CLI/env strings such as "agy", "antigravity", "claude", "codex", "chatgpt", "openai", "auto".
    public static func parse(_ raw: String) -> AIProvider? {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "auto": return .auto
        case "antigravity", "agy", "gemini": return .antigravity
        case "claude", "anthropic": return .claude
        case "chatgpt", "codex", "gpt", "openai": return .chatgpt
        default: return nil
        }
    }

    /// Friendly label for persisted provider identifiers (including legacy "codex").
    public static func displayName(for rawID: String) -> String {
        parse(rawID)?.displayName ?? rawID
    }

    private static let defaultsKey = "aiProvider"

    /// Active AI provider preference (env `BOE_AI_PROVIDER` overrides saved app preference).
    public static var selected: AIProvider {
        if let env = ProcessInfo.processInfo.environment["BOE_AI_PROVIDER"], let parsed = parse(env) {
            return parsed
        }
        if let saved = UserDefaults.standard.string(forKey: defaultsKey), let parsed = parse(saved) {
            return parsed
        }
        return .auto
    }

    public static func setSelected(_ provider: AIProvider) {
        UserDefaults.standard.set(provider.rawValue, forKey: defaultsKey)
    }

    /// Resolves which concrete providers should be tried, in order.
    /// Picking a specific provider only uses that provider; `.auto` tries installed ones in order.
    public func candidateOrder(installedCheck: (AIProvider) -> Bool = { $0.isInstalled }) -> [AIProvider] {
        guard self == .auto else { return [self] }
        let installed = Self.concrete.filter(installedCheck)
        return installed.isEmpty ? Self.concrete : installed
    }

    // MARK: - Antigravity stream-json helpers

    /// Encodes a single user prompt line for `agy --input-format stream-json --output-format stream-json`.
    public static func encodeAntigravityInput(_ prompt: String) throws -> String {
        let payload: [String: Any] = ["event": "user", "message": ["content": prompt]]
        let data = try JSONSerialization.data(withJSONObject: payload, options: [])
        return String(decoding: data, as: UTF8.self) + "\n"
    }

    public struct AntigravityStreamResult: Equatable {
        public var status: String
        public var response: String
        public var error: String?
    }

    /// Parses NDJSON output emitted by `agy --output-format stream-json`.
    public static func parseAntigravityStream(_ stdout: String) -> AntigravityStreamResult? {
        var finalResult: AntigravityStreamResult?
        var streamedText = ""
        for rawLine in stdout.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard line.hasPrefix("{"), let data = line.data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let event = obj["event"] as? String else { continue }
            if event == "step_update", let step = obj["step_update"] as? [String: Any],
               step["step_type"] as? String == "agent_response",
               let delta = step["text_delta"] as? String {
                streamedText += delta
            } else if event == "result", let res = obj["result"] as? [String: Any] {
                let status = (res["status"] as? String) ?? "SUCCESS"
                let response = (res["response"] as? String) ?? streamedText
                let error = res["error"] as? String
                finalResult = AntigravityStreamResult(status: status, response: response, error: error)
            }
        }
        if let finalResult { return finalResult }
        if !streamedText.isEmpty {
            return AntigravityStreamResult(status: "SUCCESS", response: streamedText, error: nil)
        }
        return nil
    }

    // MARK: - Unified Runners

    /// Runs a text-only prompt (no file/shell tools) using the chosen concrete provider.
    public static func callText(_ provider: AIProvider, prompt: String, timeout: TimeInterval = 600) throws -> String {
        switch provider {
        case .auto:
            let order = provider.candidateOrder()
            var errors: [String] = []
            for p in order {
                do { return try callText(p, prompt: prompt, timeout: timeout) }
                catch { errors.append("\(p.displayName): \(error.localizedDescription)") }
            }
            throw EngineError.toolFailed("AI", 1, errors.joined(separator: "; "))

        case .antigravity:
            guard let agy = Tools.find("agy") else {
                throw EngineError.other("Antigravity CLI (agy) is not installed. Run: \(AIProvider.antigravity.installHint)")
            }
            let input = try encodeAntigravityInput(prompt)
            let secs = max(30, Int(timeout))
            let r = try run(agy, ["--input-format", "stream-json", "--output-format", "stream-json",
                                  "--disable-slash-commands", "--print-timeout", "\(secs)s"],
                            stdin: input, timeout: timeout, cwd: NSTemporaryDirectory())
            if let parsed = parseAntigravityStream(r.stdout) {
                if parsed.status == "SUCCESS" { return parsed.response }
                throw EngineError.toolFailed("Antigravity", r.status, parsed.error ?? String((r.stderr + r.stdout).suffix(800)))
            }
            guard r.status == 0 else {
                throw EngineError.toolFailed("Antigravity", r.status, String((r.stderr + r.stdout).suffix(800)))
            }
            return r.stdout

        case .claude:
            guard let claude = Tools.find("claude") else {
                throw EngineError.other("Claude Code CLI (claude) is not installed. Run: \(AIProvider.claude.installHint)")
            }
            let t0 = Date()
            let r = try run(claude, ["-p", "--output-format", "text", "--tools", ""],
                            stdin: prompt, timeout: timeout, cwd: NSTemporaryDirectory())
            if r.status != 0, timeout > 5, Date().timeIntervalSince(t0) > timeout - 5 {
                throw EngineError.other("Claude timed out after \(Int(timeout / 60)) minutes")
            }
            guard r.status == 0 else {
                throw EngineError.toolFailed("Claude", r.status, String((r.stderr + r.stdout).suffix(800)))
            }
            return r.stdout

        case .chatgpt:
            guard let codex = Tools.find("codex") else {
                throw EngineError.other("ChatGPT / Codex CLI (codex) is not installed. Run: \(AIProvider.chatgpt.installHint)")
            }
            let out = NSTemporaryDirectory() + "boe_codex_\(UUID().uuidString).txt"
            defer { try? FileManager.default.removeItem(atPath: out) }
            let r = try run(codex, ["exec", "--skip-git-repo-check", "--sandbox", "read-only", "--ephemeral", "-o", out, "-"],
                            stdin: prompt, timeout: timeout, cwd: NSTemporaryDirectory())
            guard r.status == 0 else {
                throw EngineError.toolFailed("ChatGPT", r.status, String((r.stderr + r.stdout).suffix(800)))
            }
            return (try? String(contentsOfFile: out, encoding: .utf8)) ?? r.stdout
        }
    }

    /// Runs a prompt that needs read access to files/images in `cwd` (B-roll notes, reference video frames).
    public static func callWorkspaceRead(prompt: String, cwd: String, provider: AIProvider = .selected, timeout: TimeInterval = 900) throws -> (provider: AIProvider, text: String) {
        var errors: [String] = []
        for p in provider.candidateOrder() {
            do {
                switch p {
                case .antigravity:
                    guard let agy = Tools.find("agy") else { throw EngineError.toolMissing("agy") }
                    let input = try encodeAntigravityInput(prompt)
                    let r = try run(agy, ["--input-format", "stream-json", "--output-format", "stream-json",
                                          "--dangerously-skip-permissions", "--print-timeout", "\(max(60, Int(timeout)))s"],
                                    stdin: input, timeout: timeout, cwd: cwd)
                    if let parsed = parseAntigravityStream(r.stdout), parsed.status == "SUCCESS" {
                        return (p, parsed.response)
                    }
                    throw EngineError.toolFailed("Antigravity", r.status, String((r.stderr + r.stdout).suffix(800)))

                case .claude:
                    guard let claude = Tools.find("claude") else { throw EngineError.toolMissing("claude") }
                    let r = try run(claude, ["-p", "--output-format", "text", "--allowedTools", "Read", "--permission-mode", "acceptEdits"],
                                    stdin: prompt, timeout: timeout, cwd: cwd)
                    guard r.status == 0 else { throw EngineError.toolFailed("Claude", r.status, String((r.stderr + r.stdout).suffix(800))) }
                    return (p, r.stdout)

                case .chatgpt:
                    guard let codex = Tools.find("codex") else { throw EngineError.toolMissing("codex") }
                    let out = NSTemporaryDirectory() + "boe_codex_read_\(UUID().uuidString).txt"
                    defer { try? FileManager.default.removeItem(atPath: out) }
                    let r = try run(codex, ["exec", "--skip-git-repo-check", "--sandbox", "read-only", "--ephemeral", "-C", cwd, "-o", out, "-"],
                                    stdin: prompt, timeout: timeout, cwd: cwd)
                    guard r.status == 0 else { throw EngineError.toolFailed("ChatGPT", r.status, String((r.stderr + r.stdout).suffix(800))) }
                    return (p, (try? String(contentsOfFile: out, encoding: .utf8)) ?? r.stdout)

                case .auto:
                    continue
                }
            } catch {
                errors.append("\(p.displayName): \(error.localizedDescription)")
            }
        }
        throw EngineError.toolFailed("AI", 1, errors.joined(separator: "; "))
    }

    /// Runs the motion graphics design agent inside `dir` using the chosen provider (Antigravity, Claude, or ChatGPT).
    public static func runDesignAgent(prompt: String, dir: String, hyperframes: String,
                                      provider: AIProvider = .selected, timeout: TimeInterval = 1800,
                                      progress: @escaping (String) -> Void) throws -> String {
        let candidates = provider.candidateOrder()
        guard let active = candidates.first(where: \.isInstalled) ?? candidates.first else {
            throw EngineError.other("No AI CLI installed. Install Antigravity (agy), Claude (claude), or ChatGPT (codex).")
        }

        switch active {
        case .antigravity:
            guard let agy = Tools.find("agy") else {
                throw EngineError.other("Antigravity CLI (agy) is not installed. Run: \(AIProvider.antigravity.installHint)")
            }
            let input = try encodeAntigravityInput(prompt)
            var final = "", failed = false, errMsg = ""
            let r = try runStreaming(agy, ["--input-format", "stream-json", "--output-format", "stream-json",
                                           "--dangerously-skip-permissions", "--print-timeout", "\(max(60, Int(timeout)))s"],
                                     stdin: input, timeout: timeout, cwd: dir) { line in
                guard let d = line.data(using: .utf8), let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
                      let event = o["event"] as? String else { return }
                if event == "result", let res = o["result"] as? [String: Any] {
                    final = (res["response"] as? String) ?? final
                    let status = (res["status"] as? String) ?? "SUCCESS"
                    failed = status != "SUCCESS"
                    errMsg = (res["error"] as? String) ?? ""
                } else if event == "step_update", let step = o["step_update"] as? [String: Any] {
                    let stype = (step["step_type"] as? String ?? "").lowercased()
                    if stype.contains("write") || stype.contains("edit") { progress("Designing with Antigravity") }
                    else if stype.contains("command") || stype.contains("shell") { progress("Checking & reviewing frames") }
                    else if stype.contains("read") { progress("Reading brief & frames") }
                }
            }
            if r.status != 0 || failed {
                throw EngineError.toolFailed("Antigravity design agent", r.status, String((errMsg.isEmpty ? (final.isEmpty ? r.stderr : final) : errMsg).suffix(1500)))
            }
            return final.split(separator: "\n").last.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? "Done"

        case .claude:
            guard let claude = Tools.find("claude") else {
                throw EngineError.other("Claude Code CLI (claude) is not installed. Run: \(AIProvider.claude.installHint)")
            }
            let allowed = ["Read", "Write", "Edit", "Glob", "Grep", "Skill",
                           "Bash(npx --yes \(hyperframes):*)", "Bash(npx hyperframes:*)", "Bash(bash review.sh:*)",
                           "Bash(ls:*)", "Bash(cat:*)", "Bash(mkdir:*)", "Bash(cp:*)", "Bash(ffprobe:*)", "Bash(ffmpeg:*)"]
            var final = "", failed = false
            let r = try runStreaming(claude, ["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "acceptEdits",
                                              "--allowedTools"] + allowed, stdin: prompt, timeout: timeout, cwd: dir) { line in
                guard let d = line.data(using: .utf8), let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any] else { return }
                if o["type"] as? String == "result" {
                    final = (o["result"] as? String) ?? ""
                    failed = (o["is_error"] as? Bool) ?? false
                    return
                }
                guard o["type"] as? String == "assistant", let m = o["message"] as? [String: Any],
                      let content = m["content"] as? [[String: Any]] else { return }
                for c in content where c["type"] as? String == "tool_use" {
                    let name = c["name"] as? String ?? "", input = c["input"] as? [String: Any] ?? [:]
                    let cmd = input["command"] as? String ?? ""
                    if name == "Bash" {
                        if cmd.hasPrefix("bash review.sh") || cmd.contains("&& bash review.sh") { progress("Reviewing it over the footage") }
                        else if cmd.contains(" check") { progress("Checking layout and contrast") }
                        else if cmd.contains(" lint") { progress("Checking the build") }
                        else if cmd.contains(" add ") || cmd.contains(" catalog") { progress("Looking at registry pieces") }
                    } else if name == "Write" || name == "Edit" {
                        progress("Designing")
                    } else if name == "Read", (input["file_path"] as? String ?? "").contains("sheet.jpg") {
                        progress("Looking at the frames")
                    } else if name == "Skill" {
                        progress("Reading the HyperFrames guide")
                    }
                }
            }
            if r.status != 0 || failed {
                throw EngineError.toolFailed("Claude design agent", r.status, String((final.isEmpty ? r.stderr : final).suffix(1500)))
            }
            return final.split(separator: "\n").last.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? "Done"

        case .chatgpt:
            guard let codex = Tools.find("codex") else {
                throw EngineError.other("ChatGPT / Codex CLI (codex) is not installed. Run: \(AIProvider.chatgpt.installHint)")
            }
            progress("Designing with ChatGPT")
            let out = NSTemporaryDirectory() + "boe_codex_gfx_\(UUID().uuidString).txt"
            defer { try? FileManager.default.removeItem(atPath: out) }
            let r = try run(codex, ["exec", "--skip-git-repo-check", "--sandbox", "workspace-write", "--approve-for-me", "-C", dir, "-o", out, "-"],
                            stdin: prompt, timeout: timeout, cwd: dir)
            guard r.status == 0 else {
                throw EngineError.toolFailed("ChatGPT design agent", r.status, String((r.stderr + r.stdout).suffix(1500)))
            }
            let text = (try? String(contentsOfFile: out, encoding: .utf8)) ?? r.stdout
            return text.split(separator: "\n").last.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? "Done"

        case .auto:
            throw EngineError.other("No AI CLI available.")
        }
    }
}
