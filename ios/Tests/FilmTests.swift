import AVFoundation
import XCTest

@testable import Tether

/// Videos made smaller, as those too big to send are.
final class FilmTests: XCTestCase {
    /// Filmed upright at 60 frames a second, which cameras save sideways.
    func testSmallerAndUpright() async throws {
        let parts = Parts()
        let film = try await shrink("sideways.mp4", most: 180_000) { parts.add($0) }
        let track = try await video(film)
        let (size, turn, rate) = try await track.load(.naturalSize, .preferredTransform, .nominalFrameRate)
        XCTAssertEqual(turn, .identity)
        XCTAssertGreaterThan(size.height, size.width)
        XCTAssertEqual(size.height / size.width, 16 / 9, accuracy: 0.02)
        XCTAssertEqual(rate, 30, accuracy: 1)
        let length = try await film.load(.duration)
        XCTAssertEqual(length.seconds, 3, accuracy: 0.15)
        let sound = try await film.loadTracks(withMediaType: .audio)
        XCTAssertEqual(sound.count, 1)
        // It may take more than one go to get it small enough.
        XCTAssert(parts.all.allSatisfy { (0...1).contains($0) }, "\(parts.all)")
        XCTAssertGreaterThan(parts.all.last ?? 0, 0.5)
        // Red at the top when held upright, blue at the bottom.
        let (top, bottom) = try await (color(film, 0.5, 0.1), color(film, 0.5, 0.9))
        XCTAssertGreaterThan(top.red, top.blue + 80)
        XCTAssertGreaterThan(bottom.blue, bottom.red + 80)
    }

    func testOrdinaryColors() async throws {
        let film = try await shrink("hdr.mov", most: 90_000) { _ in }
        let formats = try await video(film).load(.formatDescriptions)
        let format = try XCTUnwrap(formats.first)
        XCTAssertEqual(format.mediaSubType, .h264)
        let transfer = CMFormatDescriptionGetExtension(format, extensionKey: kCMFormatDescriptionExtension_TransferFunction) as? String
        XCTAssertEqual(transfer, AVVideoTransferFunction_ITU_R_709_2)
        // Six stripes, the first red and the fourth blue.
        let (first, fourth) = try await (color(film, 1 / 12, 0.8), color(film, 7 / 12, 0.8))
        XCTAssertGreaterThan(first.red, first.blue + 50)
        XCTAssertGreaterThan(fourth.blue, fourth.red + 50)
    }

    func testTooLong() async throws {
        do {
            _ = try await shrink("sideways.mp4", most: 5_000) { _ in }
            XCTFail("a film of no quality at all")
        } catch let error as Outgoing.Failure {
            XCTAssertEqual(error.errorDescription, "That video is too long to send (100 MB at most).")
        }
    }

    func testStopped() async throws {
        let from = try clip("sideways.mp4"), into = place()
        let work = Task { try await Film.shrink(from, into: into, most: 180_000) { _ in } }
        try await Task.sleep(for: .milliseconds(100))
        work.cancel()
        do {
            try await work.value
            XCTFail("went on")
        } catch is CancellationError {}
    }

    /// What it told how far it was, from whichever thread.
    private final class Parts: @unchecked Sendable {
        private let lock = NSLock()
        private var told: [Double] = []
        func add(_ part: Double) { lock.withLock { told.append(part) } }
        var all: [Double] { lock.withLock { told } }
    }

    private func clip(_ name: String) throws -> URL {
        try XCTUnwrap(Bundle(for: Self.self).url(forResource: name, withExtension: nil))
    }

    private func place() -> URL {
        let url = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).mp4")
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }

    private func shrink(_ name: String, most: Int, progress: @escaping (Double) -> Void) async throws -> AVURLAsset {
        let from = try clip(name), into = place()
        XCTAssertGreaterThan(try FileManager.default.size(of: from), most)
        try await Film.shrink(from, into: into, most: most, progress: progress)
        XCTAssertLessThanOrEqual(try FileManager.default.size(of: into), most)
        return AVURLAsset(url: into)
    }

    private func video(_ film: AVAsset) async throws -> AVAssetTrack {
        let tracks = try await film.loadTracks(withMediaType: .video)
        return try XCTUnwrap(tracks.first)
    }

    /// In the first frame, that far across and down.
    private func color(_ film: AVAsset, _ across: Double, _ down: Double) async throws -> (red: Int, blue: Int) {
        let frame = try await AVAssetImageGenerator(asset: film).image(at: .zero).image
        var pixel = [UInt8](repeating: 0, count: 4)
        let context = try XCTUnwrap(CGContext(
            data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ))
        // Drawing counts from the bottom up.
        let (width, height) = (Double(frame.width), Double(frame.height))
        context.draw(frame, in: CGRect(x: -width * across, y: -height * (1 - down), width: width, height: height))
        return (Int(pixel[0]), Int(pixel[2]))
    }
}
