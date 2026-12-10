import XCTest
@testable import CutEngine

/// Loads a project produced by Nextdraft's "Bang On Pro" export.
/// Set BOE_INTEROP_PROJECT to the exported folder (Nextdraft: tests/interop/bangon-export.test.ts
/// writes it when BOE_INTEROP_OUT is set). Skipped otherwise.
final class NextdraftInteropTests: XCTestCase {
    func testLoadsNextdraftExport() throws {
        guard let dir = ProcessInfo.processInfo.environment["BOE_INTEROP_PROJECT"], !dir.isEmpty else {
            throw XCTSkip("BOE_INTEROP_PROJECT not set")
        }
        let project = try ProjectFiles.load(dir + "/project.json")
        XCTAssertEqual(project.version, 2)
        XCTAssertFalse(project.media.isEmpty)
        XCTAssertFalse(project.clips.isEmpty)
        XCTAssertTrue(FileManager.default.fileExists(atPath: project.media[0].path))
        XCTAssertGreaterThan(project.media[0].duration, 2.5)
    }
}
