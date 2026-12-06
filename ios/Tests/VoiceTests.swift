import AVFoundation
import XCTest

@testable import Tether

/// Voice messages between Apple's CAF files and everyone else's Ogg ones.
final class VoiceTests: XCTestCase {
    @MainActor
    func testRecordingTravelsAsOggAndPlaysBack() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "tone-\(UUID().uuidString).caf")
        defer { try? FileManager.default.removeItem(at: file) }
        try autoreleasepool {
            let output = try AVAudioFile(forWriting: file, settings: VoiceRecorder.settings)
            let format = output.processingFormat
            let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 96_000))
            buffer.frameLength = 96_000
            for frame in 0..<96_000 {
                buffer.floatChannelData![0][frame] = 0.5 * sinf(2 * .pi * 440 * Float(frame) / 48_000)
            }
            try output.write(from: buffer)
        }
        let ogg = try voiceFromCaf(caf: Data(contentsOf: file))
        XCTAssertEqual(ogg.prefix(4), Data("OggS".utf8))
        XCTAssertEqual(try VoicePlayer.player(for: ogg, mime: "audio/ogg").duration, 2, accuracy: 0.1)

        // And it's still the tone, not silence or noise.
        try voiceToCaf(ogg: ogg).write(to: file)
        let input = try AVAudioFile(forReading: file)
        let decoded = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: input.processingFormat, frameCapacity: 96_000))
        try input.read(into: decoded)
        let samples = UnsafeBufferPointer(start: decoded.floatChannelData![0], count: Int(decoded.frameLength)).dropFirst(9_600).prefix(48_000)
        let crossings = zip(samples, samples.dropFirst()).filter { ($0 < 0) != ($1 < 0) }.count
        XCTAssertEqual(Double(crossings), 880, accuracy: 20)
        XCTAssertGreaterThan(samples.max() ?? 0, 0.3)
    }
}
