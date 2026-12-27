import AVFoundation
import LiveKit
import os

/// Hears how loud somebody talks, for as long as it's kept. Nothing stays of what it hears.
final class Listening: NSObject, AudioRenderer {
    private let heard = OSAllocatedUnfairLock(initialState: Heard())

    /// From 0 to 1. None if nothing comes.
    var loudness: Double? {
        let now = ProcessInfo.processInfo.systemUptime
        return heard.withLock { $0.loudness(at: now) }
    }

    /// The next 10 ms, on a thread of LiveKit's.
    func render(pcmBuffer: AVAudioPCMBuffer) {
        guard let loud = Self.level(pcmBuffer) else { return }
        let now = ProcessInfo.processInfo.systemUptime
        let lasting = Double(pcmBuffer.frameLength) / pcmBuffer.format.sampleRate
        heard.withLock { $0.sound(loud, lasting: lasting, at: now) }
    }

    /// How loud it is, as a share of the loudest there can be. A voice is the same in every channel.
    private static func level(_ sound: AVAudioPCMBuffer) -> Double? {
        let samples = Int(sound.frameLength)
        guard samples > 0, sound.format.sampleRate > 0 else { return nil }
        func mean(_ sample: (Int) -> Double) -> Double {
            var squares = 0.0
            for at in 0..<samples {
                let sample = sample(at * sound.stride)
                squares += sample * sample
            }
            return (squares / Double(samples)).squareRoot()
        }
        if let whole = sound.int16ChannelData?[0] { return mean { Double(whole[$0]) / 32_768 } }
        if let parts = sound.floatChannelData?[0] { return mean { Double(parts[$0]) } }
        return nil
    }
}
