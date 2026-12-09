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
