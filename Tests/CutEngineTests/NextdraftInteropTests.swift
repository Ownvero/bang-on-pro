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

        if project.name == "Interop Multitrack" {
            XCTAssertEqual(project.media.map(\.fileName), ["talking-head.mp4", "second camera.mp4"])
            XCTAssertTrue(project.media.allSatisfy { FileManager.default.fileExists(atPath: $0.path) })
            XCTAssertEqual(project.clips.map(\.assetId), Array(repeating: project.media[0].id, count: 2))
            XCTAssertEqual(project.clips.map(\.srcIn), [0.25, 1.75])
            XCTAssertEqual(project.clips.map(\.srcOut), [1.25, 2.75])
            XCTAssertEqual(project.duration, 2)

            let graphic = try XCTUnwrap(project.placedGraphics.first)
            XCTAssertEqual(project.placedGraphics.count, 1)
            XCTAssertEqual(graphic.start, 1.25, accuracy: 0.001)
            XCTAssertEqual(graphic.graphic.duration, 0.75, accuracy: 0.001)
            let movie = try XCTUnwrap(graphic.graphic.movie)
            XCTAssertEqual(URL(fileURLWithPath: movie).lastPathComponent, "graphics.mov")
            XCTAssertTrue(FileManager.default.fileExists(atPath: movie))

            let sound = try XCTUnwrap(project.placedSounds.first)
            XCTAssertEqual(project.placedSounds.count, 1)
            XCTAssertEqual(sound.start, 0.5, accuracy: 0.001)
            XCTAssertEqual(sound.sound.duration, 1.5, accuracy: 0.001)
            XCTAssertEqual(sound.sound.kind, .music)
            XCTAssertEqual(sound.sound.path, project.soundFiles.first?.path)
            XCTAssertTrue(FileManager.default.fileExists(atPath: sound.sound.path))

            let analysis = try XCTUnwrap(Analyzer(projectDir: dir).loadAnalysis(project.media[0]))
            XCTAssertEqual(analysis.assetId, project.media[0].id)
            XCTAssertEqual(analysis.transcribed, true)
            XCTAssertEqual(analysis.words.map(\.text), ["First", "Second"])
            XCTAssertFalse(analysis.envelope.isEmpty)
        }

        // A moved original remains an offline reference. Loading the project preserves the edit.
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: tmp) }
        var offline = project
        offline.media[0].path = tmp.appendingPathComponent("offline.mp4").path
        let offlineProjectPath = tmp.appendingPathComponent("project.json").path
        try ProjectFiles.save(offline, to: offlineProjectPath)
        let openedOffline = try ProjectFiles.load(offlineProjectPath)
        XCTAssertEqual(openedOffline.media[0].path, offline.media[0].path)
        XCTAssertFalse(FileManager.default.fileExists(atPath: openedOffline.media[0].path))
        XCTAssertEqual(openedOffline.clips, project.clips)
        XCTAssertTrue(FileManager.default.fileExists(atPath: project.media[0].path))
    }
}
