import Foundation
import XCTest
@testable import CutEngine

final class ExportIntegrityTests: XCTestCase {
    private func asset(_ id: String, at path: String, audio: Bool = true) -> MediaAsset {
        MediaAsset(id: id, path: path, duration: 20, fpsNum: 25, fpsDen: 1,
                   width: 1920, height: 1080, hasAudio: audio)
    }

    func testExportersRejectSourceMediaDestinations() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let source = root.appendingPathComponent("camera.mov")
        let bytes = Data("original footage".utf8)
        try bytes.write(to: source)
        let alias = root.appendingPathComponent("camera-reference.mov")
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: source)
        let project = Project(name: "Edit", media: [asset("camera", at: source.path)], clips: [], removed: [], pacing: .tight)

        XCTAssertThrowsError(try Exporter.writeOTIO(project, to: source.path))
        XCTAssertThrowsError(try PremiereXML.write(project, to: alias.path))
        XCTAssertThrowsError(try Exporter.writeCaptions([], to: source.path, for: project))
        XCTAssertEqual(try Data(contentsOf: source), bytes)
        XCTAssertEqual(try Data(contentsOf: alias), bytes)
    }

    func testPremiereUsesNTSCFramesAndAnEscapedRelinkURL() {
        var camera = asset("camera", at: "/tmp/footage #100%.mov")
        camera.fpsNum = 24000
        camera.fpsDen = 1001
        camera.duration = 1001
        let project = Project(name: "NTSC Edit", media: [camera],
                              clips: [Clip(assetId: camera.id, srcIn: 0, srcOut: 1001)], removed: [], pacing: .tight)
        let xml = PremiereXML.xml(project)
        XCTAssertTrue(xml.contains("<duration>24000</duration><rate><timebase>24</timebase><ntsc>TRUE</ntsc></rate>"))
        XCTAssertTrue(xml.contains("<pathurl>file://localhost/tmp/footage%20%23100%25.mov</pathurl>"))
    }

    func testOTIORetainsOverlappingBRollAndSoundLanes() throws {
        let camera = asset("camera", at: "/tmp/camera.mov", audio: false)
        let cameraWithAudio = asset("camera2", at: "/tmp/camera2.mov")
        let detail = asset("broll", at: "/tmp/Detail %.mov", audio: false)
        var project = Project(name: "Multitrack", media: [camera, cameraWithAudio, detail], clips: [
            Clip(assetId: camera.id, srcIn: 0, srcOut: 5),
            Clip(assetId: cameraWithAudio.id, srcIn: 0, srcOut: 5),
        ], removed: [], pacing: .tight)
        project.overlays = [
            Overlay(id: "detail1", assetId: detail.id, srcIn: 0, srcOut: 3, anchorAsset: camera.id, anchorSource: 0),
            Overlay(id: "detail2", assetId: detail.id, srcIn: 2, srcOut: 5, anchorAsset: camera.id, anchorSource: 1),
            Overlay(id: "detail3", assetId: detail.id, srcIn: 4, srcOut: 8, anchorAsset: camera.id, anchorSource: 2),
        ]
        project.overlays[2].track = 3
        project.sounds = [
            SoundClip(id: "music", kind: .music, path: "/tmp/music.wav", duration: 6, anchorAsset: camera.id, anchorSource: 0),
            SoundClip(id: "hit", kind: .sfx, path: "/tmp/hit.wav", duration: 1, anchorAsset: camera.id, anchorSource: 3),
        ]
        let out = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".otio")
        defer { try? FileManager.default.removeItem(at: out) }
        try Exporter.writeOTIO(project, to: out.path)
        let document = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: out)) as? [String: Any])
        let stack = try XCTUnwrap(document["tracks"] as? [String: Any])
        let tracks = try XCTUnwrap(stack["children"] as? [[String: Any]])
        XCTAssertEqual(tracks.compactMap { $0["name"] as? String }, ["V1", "V2", "V2.2", "V3", "A1", "A2", "A3"])

        func children(_ track: String) throws -> [[String: Any]] {
            try XCTUnwrap(tracks.first { $0["name"] as? String == track }?["children"] as? [[String: Any]])
        }
        func mediaURL(_ track: String) throws -> String {
            let clip = try XCTUnwrap(try children(track).first { $0["OTIO_SCHEMA"] as? String == "Clip.2" })
            let refs = try XCTUnwrap(clip["media_references"] as? [String: [String: Any]])
            return try XCTUnwrap(refs["DEFAULT_MEDIA"]?["target_url"] as? String)
        }
        XCTAssertEqual(try children("A1").first?["OTIO_SCHEMA"] as? String, "Gap.1")
        XCTAssertTrue(try mediaURL("V2.2").hasSuffix("Detail%20%25.mov"))
        XCTAssertTrue(try mediaURL("V3").hasSuffix("Detail%20%25.mov"))
        XCTAssertTrue(try mediaURL("A2").hasSuffix("music.wav"))
        XCTAssertTrue(try mediaURL("A3").hasSuffix("hit.wav"))
    }
}
