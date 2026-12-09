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
/// touch the disk. Voice messages play here rather than in their row, so one
/// keeps going when new messages push it off the screen or you scroll away;
/// its row shows it again when it's back.
@MainActor @Observable
final class VoicePlayer: NSObject, AVAudioPlayerDelegate {
    static let shared = VoicePlayer()
    @ObservationIgnored private var player: AVAudioPlayer?
    /// The voice message playing or paused, by its blob id.
    private(set) var blobId: String?
    private(set) var playing = false
    private(set) var loading: String?
    private(set) var failed: String?
    /// Moved by hand: what's shown follows even while paused.
    private(set) var moved = 0

    /// CallKit set the session up for a call.
    private static var inCall: Bool {
        [.voiceChat, .videoChat].contains(AVAudioSession.sharedInstance().mode) && AVAudioSession.sharedInstance().category == .playAndRecord
    }

    /// Seconds in, for the one playing.
    var position: TimeInterval? { player?.currentTime }
    var length: TimeInterval? { player.map(\.duration).flatMap { $0 > 0 ? $0 : nil } }

    static func stopCurrent() {
        shared.stop()
    }

    func toggle(_ client: TetherClient, _ attachment: Attachment) {
        if let player, blobId == attachment.blobId {
            if playing { player.pause() } else { play(player) }
            playing = player.isPlaying
            return
        }
        load(client, attachment, from: nil)
    }

    /// Go to a place in it; one that isn't playing starts from there.
    func seek(_ client: TetherClient, _ attachment: Attachment, to seconds: TimeInterval) {
        if let player, blobId == attachment.blobId {
            player.currentTime = seconds
            moved += 1
            return
        }
        load(client, attachment, from: seconds)
    }

    private func load(_ client: TetherClient, _ attachment: Attachment, from: TimeInterval?) {
        if loading == attachment.blobId { return }
        stop()
        let id = attachment.blobId
        blobId = id
        loading = id
        failed = nil
        Task {
            defer { if loading == id { loading = nil } }
            do {
                let sound = try await client.downloadAttachment(attachment: attachment)
                let player = try Self.player(for: sound, mime: attachment.mime)
                // Another was started meanwhile.
                guard blobId == id else { return }
                player.delegate = self
                if let from { player.currentTime = from }
                self.player = player
                play(player)
                playing = player.isPlaying
            } catch {
                if blobId == id {
                    failed = id
                    blobId = nil
                }
            }
        }
    }

    static func player(for sound: Data, mime: String) throws -> AVAudioPlayer {
        mime.hasPrefix("audio/ogg")
            ? try AVAudioPlayer(data: voiceToCaf(ogg: sound), fileTypeHint: AVFileType.caf.rawValue)
            : try AVAudioPlayer(data: sound)
    }

    private func play(_ player: AVAudioPlayer) {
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
        blobId = nil
        guard player != nil else { return }
        player?.stop()
        player = nil
        playing = false
        Self.doneWithSpeaker()
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in if self.player === player { self.stop() } }
    }
}

struct VoiceMessageView: View {
    let client: TetherClient
    let attachment: Attachment
    /// Where the slider is while you drag it.
    @State private var dragging: TimeInterval?
    private var voice: VoicePlayer { .shared }

    var body: some View {
        let mine = voice.blobId == attachment.blobId
        let playing = mine && voice.playing
        HStack {
            Button(playing ? "Pause" : "Play", systemImage: playing ? "pause.fill" : "play.fill") {
                voice.toggle(client, attachment)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.bordered)
            .buttonBorderShape(.circle)
            .disabled(voice.loading == attachment.blobId)
            TimelineView(.periodic(from: .now, by: playing ? 0.25 : 60)) { _ in
                let _ = voice.moved
                let length = (mine ? voice.length : nil) ?? attachment.durationMs.map { Double($0) / 1000 } ?? 1
                let at = min(dragging ?? (mine ? voice.position ?? 0 : 0), length)
                // A recording, or any other sound file.
                let icon = attachment.voice ? "🎤" : "🎵"
                VStack(alignment: .leading, spacing: 0) {
                    Slider(value: Binding(get: { at }, set: { dragging = $0 }), in: 0...max(length, 0.1)) { editing in
                        guard !editing, let to = dragging else { return }
                        voice.seek(client, attachment, to: to)
                        dragging = nil
                    }
                    .accessibilityLabel("Where it's at")
                    .frame(maxWidth: 240)
                    Text(voice.failed == attachment.blobId
                        ? "Couldn't play it"
                        : "\(icon) " + (mine || dragging != nil ? "\(clock(at)) / \(clock(length))" : clock(length)))
                        .monospacedDigit()
                        .font(.footnote)
                }
            }
        }
    }
}

func clock(_ seconds: TimeInterval) -> String {
    let whole = Int(seconds.rounded())
    return String(format: "%d:%02d", whole / 60, whole % 60)
}
