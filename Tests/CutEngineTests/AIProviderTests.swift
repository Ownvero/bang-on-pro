import XCTest
@testable import CutEngine

final class AIProviderTests: XCTestCase {

    func testParseAndDisplayNames() {
        XCTAssertEqual(AIProvider.parse("antigravity"), .antigravity)
        XCTAssertEqual(AIProvider.parse("agy"), .antigravity)
        XCTAssertEqual(AIProvider.parse("claude"), .claude)
        XCTAssertEqual(AIProvider.parse("chatgpt"), .chatgpt)
        XCTAssertEqual(AIProvider.parse("codex"), .chatgpt)
        XCTAssertEqual(AIProvider.parse("auto"), .auto)
        XCTAssertNil(AIProvider.parse("unknown"))

        XCTAssertEqual(AIProvider.displayName(for: "agy"), "Antigravity")
        XCTAssertEqual(AIProvider.displayName(for: "claude"), "Claude")
        XCTAssertEqual(AIProvider.displayName(for: "codex"), "ChatGPT")
        XCTAssertEqual(AIProvider.displayName(for: "chatgpt"), "ChatGPT")
    }

    func testCandidateOrderRespectsExplicitChoiceAndAutoFallback() {
        XCTAssertEqual(AIProvider.antigravity.candidateOrder(installedCheck: { _ in true }), [.antigravity])
        XCTAssertEqual(AIProvider.claude.candidateOrder(installedCheck: { _ in false }), [.claude])
        XCTAssertEqual(AIProvider.chatgpt.candidateOrder(installedCheck: { _ in true }), [.chatgpt])

        // Auto picks installed concrete providers in order.
        XCTAssertEqual(
            AIProvider.auto.candidateOrder(installedCheck: { $0 == .claude || $0 == .chatgpt }),
            [.claude, .chatgpt]
        )
        // If none are installed, Auto still returns all concrete providers so errors are informative.
        XCTAssertEqual(
            AIProvider.auto.candidateOrder(installedCheck: { _ in false }),
            [.antigravity, .claude, .chatgpt]
        )
    }

    func testCodexScopesWritesToExplicitWorkspaceAndDisablesNetwork() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("design space")
            .resolvingSymlinksInPath().path
        let args = try AIProvider.codexArguments(executable: "/usr/local/bin/codex", workspace: dir,
                                                 write: true, output: "/tmp/design-result.txt")
        XCTAssertTrue(args.contains("--ignore-user-config"))
        XCTAssertTrue(args.contains("approval_policy=\"never\""))
        XCTAssertTrue(args.contains("permissions.editor.network.enabled=false"))
        let filesystem = try XCTUnwrap(args.first { $0.hasPrefix("permissions.editor.filesystem=") })
        XCTAssertTrue(filesystem.contains("\"\(dir)\"=\"write\""))
        XCTAssertTrue(filesystem.contains("\"\(dir)/.git\"=\"deny\""))
        XCTAssertTrue(filesystem.contains("\"/opt/homebrew/Cellar\"=\"read\""))
        XCTAssertFalse(filesystem.contains(":workspace_roots"))
    }

    func testClaudeDesignToolsRequireAvailableSandbox() throws {
        let args = try AIProvider.claudeArguments(hyperframes: "hyperframes@0.9.67")
        XCTAssertTrue(args.contains("--restricted"))
        XCTAssertTrue(args.contains("dontAsk"))
        let index = try XCTUnwrap(args.firstIndex(of: "--settings"))
        let settings = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(args[index + 1].utf8)) as? [String: Any])
        let sandbox = try XCTUnwrap(settings["sandbox"] as? [String: Any])
        XCTAssertEqual(sandbox["enabled"] as? Bool, true)
        XCTAssertEqual(sandbox["failIfUnavailable"] as? Bool, true)
        XCTAssertEqual(sandbox["allowUnsandboxedCommands"] as? Bool, false)
        let filesystem = try XCTUnwrap(sandbox["filesystem"] as? [String: Any])
        XCTAssertTrue((filesystem["allowRead"] as? [String])?.contains("/opt/homebrew/Cellar") == true)
        let permissions = try XCTUnwrap(settings["permissions"] as? [String: Any])
        XCTAssertEqual(permissions["blockWritesOutsideWorkingDirectories"] as? Bool, true)
        XCTAssertEqual(permissions["blockReadsOutsideWorkingDirectories"] as? Bool, true)
        XCTAssertTrue((permissions["allow"] as? [String])?.contains("Bash(npx --yes hyperframes@0.9.67 *)") == true)
    }

    func testAntigravityStreamJSONRoundTrip() throws {
        let encoded = try AIProvider.encodeAntigravityInput("Cut the filler words\nand tighten pauses")
        XCTAssertTrue(encoded.hasSuffix("\n"))
        let obj = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(encoded.utf8)) as? [String: Any])
        XCTAssertEqual(obj["event"] as? String, "user")
        let msg = try XCTUnwrap(obj["message"] as? [String: Any])
        XCTAssertEqual(msg["content"] as? String, "Cut the filler words\nand tighten pauses")

        let ndjson = """
        {"event":"init","conversation_id":"abc","init":{"cwd":"/tmp"}}
        {"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"{\\"reply\\":\\"Done\\""}}
        {"event":"result","result":{"status":"SUCCESS","response":"{\\"reply\\":\\"Done\\",\\"mode\\":\\"apply\\",\\"operations\\":[]}"}}
        """
        let parsed = try XCTUnwrap(AIProvider.parseAntigravityStream(ndjson))
        XCTAssertEqual(parsed.status, "SUCCESS")
        XCTAssertEqual(parsed.response, #"{"reply":"Done","mode":"apply","operations":[]}"#)
        XCTAssertNil(parsed.error)

        let errStream = """
        {"event":"result","result":{"status":"ERROR","response":"","error":"authentication required"}}
        """
        let errParsed = try XCTUnwrap(AIProvider.parseAntigravityStream(errStream))
        XCTAssertEqual(errParsed.status, "ERROR")
        XCTAssertEqual(errParsed.error, "authentication required")
    }
}
