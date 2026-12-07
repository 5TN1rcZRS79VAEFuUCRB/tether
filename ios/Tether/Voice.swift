import AVFoundation
import SwiftUI

/// Records a voice message. The file sits in the app's private temporary
/// folder only until it's sent or thrown away.
@MainActor
final class VoiceRecorder {
    struct Failure: LocalizedError {
        let errorDescription: String?
    }

    static let settings: [String: Any] = [
        AVFormatIDKey: kAudioFormatOpus,
        AVSampleRateKey: 48_000,
        AVNumberOfChannelsKey: 1,
        AVEncoderBitRateKey: 32_000,
    ]

    private let file = FileManager.default.temporaryDirectory.appending(path: "voice-\(UUID().uuidString).caf")
    private let recorder: AVAudioRecorder
    let startedAt = Date.now

    init() throws {
        VoicePlayer.stopCurrent()
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothHFP])
        try session.setActive(true)
        recorder = try AVAudioRecorder(url: file, settings: Self.settings)
        guard recorder.record() else {
            cancel()
            throw Failure(errorDescription: "Couldn't start recording.")
        }
    }

    /// Stop and hand back the recording as Ogg Opus and how long it lasts;
    /// nil if it was too short to be meant.
    func finish() throws -> (Data, UInt64)? {
        let length = recorder.currentTime
        recorder.stop()
        defer { cleanUp() }
        guard length >= 0.7 else { return nil }
        return (try voiceFromCaf(caf: Data(contentsOf: file)), UInt64(length * 1000))
    }

    func cancel() {
        recorder.stop()
        cleanUp()
    }

    private func cleanUp() {
        try? FileManager.default.removeItem(at: file)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}

/// Plays one voice message at a time, from memory: decrypted ones never
/// touch the disk.
@MainActor @Observable
final class VoicePlayer: NSObject, AVAudioPlayerDelegate {
    @ObservationIgnored private static weak var current: VoicePlayer?
    @ObservationIgnored private var player: AVAudioPlayer?
    private(set) var playing = false
    private(set) var loading = false
    private(set) var failed = false

    /// CallKit set the session up for a call.
    private static var inCall: Bool {
        [.voiceChat, .videoChat].contains(AVAudioSession.sharedInstance().mode) && AVAudioSession.sharedInstance().category == .playAndRecord
    }

    /// Seconds in, once it has been started.
    var position: TimeInterval? { player?.currentTime }

    static func stopCurrent() {
        current?.stop()
    }

    func toggle(_ client: TetherClient, _ attachment: Attachment) {
        if let player {
            if playing { player.pause() } else { play(player) }
            playing = player.isPlaying
            return
        }
        if loading { return }
        loading = true
        failed = false
        Task {
            do {
                let sound = try await client.downloadAttachment(attachment: attachment)
                let player = try Self.player(for: sound, mime: attachment.mime)
                player.delegate = self
                self.player = player
                play(player)
                playing = player.isPlaying
            } catch {
                failed = true
            }
            loading = false
        }
    }

    static func player(for sound: Data, mime: String) throws -> AVAudioPlayer {
        mime.hasPrefix("audio/ogg")
            ? try AVAudioPlayer(data: voiceToCaf(ogg: sound), fileTypeHint: AVFileType.caf.rawValue)
            : try AVAudioPlayer(data: sound)
    }

    private func play(_ player: AVAudioPlayer) {
        if Self.current !== self { Self.current?.stop() }
        Self.current = self
        Self.useSpeaker()
        player.play()
    }

    /// Get the sound ready for playing something, unless a call has it.
    static func useSpeaker() {
        if inCall { return }
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        try? AVAudioSession.sharedInstance().setActive(true)
    }

    /// Let other apps' sound carry on.
    static func doneWithSpeaker() {
        if !inCall { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
    }

    func stop() {
        guard player != nil else { return }
        player?.stop()
        player = nil
        playing = false
        if Self.current === self {
            Self.current = nil
            Self.doneWithSpeaker()
        }
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in self.stop() }
    }
}

struct VoiceMessageView: View {
    let client: TetherClient
    let attachment: Attachment
    @State private var player = VoicePlayer()

    var body: some View {
        HStack {
            Button(player.playing ? "Pause" : "Play", systemImage: player.playing ? "pause.fill" : "play.fill") {
                player.toggle(client, attachment)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.bordered)
            .buttonBorderShape(.circle)
            .disabled(player.loading)
            TimelineView(.periodic(from: .now, by: player.playing ? 0.25 : 60)) { _ in
                let total = attachment.durationMs.map { clock(Double($0) / 1000) } ?? ""
                // A recording, or any other sound file.
                let icon = attachment.voice ? "🎤" : "🎵"
                let place = player.position.map { clock($0) + (total.isEmpty ? "" : " / \(total)") } ?? total
                Text(player.failed ? "Couldn't play it" : "\(icon) \(place)")
                    .monospacedDigit()
            }
        }
        .onDisappear { player.stop() }
    }
}

func clock(_ seconds: TimeInterval) -> String {
    let whole = Int(seconds.rounded())
    return String(format: "%d:%02d", whole / 60, whole % 60)
}
