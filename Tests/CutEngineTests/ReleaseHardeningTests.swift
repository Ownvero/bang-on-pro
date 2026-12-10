import XCTest
@testable import CutEngine

final class ReleaseHardeningTests: XCTestCase {
    func testCloudGPUIsOffByDefaultAndRefusesToRun() {
        let key = "higgsfield.experimentalEnabled"
        let previous = UserDefaults.standard.object(forKey: key)
        defer { UserDefaults.standard.set(previous, forKey: key) }
        UserDefaults.standard.removeObject(forKey: key)
        XCTAssertFalse(CloudGPU.experimentalEnabled)
        XCTAssertThrowsError(try CloudGPU.listGPUs()) { err in
            XCTAssertTrue(err.localizedDescription.contains("experimental"))
        }
    }

    func testCloudGPUOptInOnlyEnablesTheLocalPreview() throws {
        let key = "higgsfield.experimentalEnabled"
        let previous = UserDefaults.standard.object(forKey: key)
        defer { UserDefaults.standard.set(previous, forKey: key) }
        CloudGPU.experimentalEnabled = true
        let project = Project(name: "Offline", media: [], clips: [], removed: [], pacing: .tight)
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        XCTAssertThrowsError(try CloudGPU.exportOnHiggsfield(project: project, preset: .hevcHigh, subtitles: [],
                                                            projectDir: root.path, outputPath: root.appendingPathComponent("out.mov").path,
                                                            settings: .init(),
                                                            onSessionID: { _ in XCTFail("A rental was started") },
                                                            progress: { _ in XCTFail("A live export was started") })) { error in
            XCTAssertEqual(error.localizedDescription, CloudGPU.liveUnavailable)
        }
        XCTAssertThrowsError(try CloudGPU.listGPUs())
        XCTAssertThrowsError(try CloudGPU.listLiveRentals())
        XCTAssertThrowsError(try CloudGPU.stopRental(sessionID: UUID().uuidString))
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.path))
    }

    func testAntigravityCannotRunToolAgents() {
        XCTAssertThrowsError(try AIProvider.callWorkspaceRead(prompt: "x", cwd: NSTemporaryDirectory(), provider: .antigravity))
        XCTAssertThrowsError(try AIProvider.runDesignAgent(prompt: "x", dir: NSTemporaryDirectory(), hyperframes: "hyperframes",
                                                            provider: .antigravity, timeout: 5, progress: { _ in }))
    }

    func testNoPermissionBypassFlagsInSources() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let sources = root.appendingPathComponent("Sources")
        let files = FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil)!
            .compactMap { $0 as? URL }.filter { $0.pathExtension == "swift" }
        for f in files {
            for line in try String(contentsOf: f, encoding: .utf8).split(separator: "\n") where !line.trimmingCharacters(in: .whitespaces).hasPrefix("//") {
                XCTAssertFalse(line.contains("\"--dangerously-skip-permissions\""), f.lastPathComponent)
                XCTAssertFalse(line.contains("\"--dangerously-bypass-approvals-and-sandbox\""), f.lastPathComponent)
            }
        }
    }
}
