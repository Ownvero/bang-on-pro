import XCTest
@testable import CutEngine

final class CloudGPUTests: XCTestCase {

    func testPrepareBundleGeneratesNVENCScriptWithGapsAndBroll() throws {
        let tmp = NSTemporaryDirectory() + "boe_cloud_gpu_test_\(UUID().uuidString)"
        try FileManager.default.createDirectory(atPath: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: tmp) }

        let a1 = MediaAsset(id: "cam1", path: tmp + "/cam1.mp4", duration: 20, fpsNum: 30, fpsDen: 1, width: 1920, height: 1080, hasAudio: true)
        let b1 = MediaAsset(id: "broll1", path: tmp + "/broll1.mp4", duration: 8, fpsNum: 30, fpsDen: 1, width: 1920, height: 1080, hasAudio: false)
        FileManager.default.createFile(atPath: a1.path, contents: Data(repeating: 0, count: 1024))
        FileManager.default.createFile(atPath: b1.path, contents: Data(repeating: 0, count: 512))

        var p = Project(name: "Podcast Ep 1", media: [a1, b1], clips: [
            Clip(id: "c1", assetId: a1.id, srcIn: 1.0, srcOut: 6.0, gapBefore: 0.5),
            Clip(id: "c2", assetId: a1.id, srcIn: 8.0, srcOut: 14.0, gapBefore: 1.25),
        ], removed: [], pacing: .tight)
        p.broll.insert(b1.id)
        var ov = Overlay(assetId: b1.id, srcIn: 0.5, srcOut: 3.5, anchorAsset: a1.id, anchorSource: 2.0)
        ov.track = 2
        p.overlays = [ov]
        p.mix.loudness = -14
        p.subtitles = Subtitles()

        let cues = [Captions.Cue(start: 0.5, end: 2.5, text: "Hello world")]
        let bundle = try CloudGPU.prepareBundle(project: p, preset: .hevcHigh, subtitles: cues, bundleDir: tmp + "/bundle")

        XCTAssertTrue(FileManager.default.fileExists(atPath: bundle.scriptPath))
        XCTAssertTrue(FileManager.default.fileExists(atPath: bundle.manifestPath))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tmp + "/bundle/filtergraph.txt"))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tmp + "/bundle/subtitles.srt"))
        XCTAssertEqual(bundle.files.count, 2)
        XCTAssertEqual(bundle.totalBytes, 1536)

        // Verify NVIDIA NVENC encoder + fallback in script.
        XCTAssertTrue(bundle.script.contains("hevc_nvenc"))
        XCTAssertTrue(bundle.script.contains("libx265"))
        XCTAssertTrue(bundle.script.contains("RENDER_COMPLETE:"))

        // Verify filtergraph contains V1 gaps, B-roll overlay, loudness, and subtitles.
        let fg = try String(contentsOfFile: tmp + "/bundle/filtergraph.txt", encoding: .utf8)
        XCTAssertTrue(fg.contains("color=c=black"))
        XCTAssertTrue(fg.contains("anullsrc=r=48000"))
        XCTAssertTrue(fg.contains("overlay=0:0:enable='between(t,"))
        XCTAssertTrue(fg.contains("loudnorm=I=-14.0"))
        XCTAssertTrue(fg.contains("subtitles='subtitles.srt'"))
    }

    func testParseGPUListRentalsAndSessionID() {
        let gpuRaw = """
        Here are the GPUs:
        {"gpus":[
          {"gpuType":"L40S","creditsPerHour":12.5,"maxGPUs":4,"highDemand":false,"contactSales":false},
          {"gpuType":"B300","creditsPerHour":80.0,"maxGPUs":8,"highDemand":true,"contactSales":false},
          {"gpuType":"H200-Cluster","creditsPerHour":500,"maxGPUs":8,"highDemand":false,"contactSales":true}
        ]}
        """
        let gpus = CloudGPU.parseGPUList(gpuRaw)
        XCTAssertEqual(gpus.count, 2) // contactSales filtered out
        XCTAssertEqual(gpus[0].gpuType, "L40S")
        XCTAssertEqual(gpus[1].gpuType, "B300")
        XCTAssertTrue(gpus[1].highDemand)

        let rentalsRaw = """
        {"rentals":[{"sessionID":"11111111-2222-3333-4444-555555555555","gpuType":"L40S","status":"working","creditsPerHour":12.5,"creditsSpent":0.4}]}
        """
        let rentals = CloudGPU.parseRentalList(rentalsRaw)
        XCTAssertEqual(rentals.count, 1)
        XCTAssertEqual(rentals[0].sessionID, "11111111-2222-3333-4444-555555555555")

        let sid = CloudGPU.extractSessionID(from: "Started box\nSESSION_ID:11111111-2222-3333-4444-555555555555\npolling...")
        XCTAssertEqual(sid, "11111111-2222-3333-4444-555555555555")
    }
}
