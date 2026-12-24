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
    @ObservationIgnored private var client: TetherClient?
    /// The voice message playing or paused, by its blob id.
    private(set) var fileId: String?
    private(set) var playing = false
    private(set) var loading: String?
    private(set) var failed: String?
    /// Moved by hand: what's shown follows even while paused.
    private(set) var moved = 0
    /// How fast voice messages play; kept for the next ones.
    private(set) var speed = max(UserDefaults.standard.float(forKey: "voice speed"), 1)
    /// The open chat, and which voice message in it follows another right
    /// away: several in a row play one after another.
    @ObservationIgnored var following: (chat: String, after: (String) -> Attachment?)?
    /// Other apps' sound is paused for a voice message.
    @ObservationIgnored private var holding = false
    /// Something else (an alarm, Siri) stopped the one playing.
    @ObservationIgnored private var interrupted = false

    override private init() {
        super.init()
        let center = NotificationCenter.default
        // Headphones unplugged: don't go on out loud.
        center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
            let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            guard reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
            MainActor.assumeIsolated { self?.pause() }
        }
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let type = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            MainActor.assumeIsolated {
                self?.interruption(began: type == AVAudioSession.InterruptionType.began.rawValue, goOn: options.contains(.shouldResume))
            }
        }
    }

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
        if let player, fileId == attachment.fileId {
            if playing { pause() } else { play(player) }
            return
        }
        load(client, attachment, from: nil)
    }

    private func pause() {
        player?.pause()
        playing = false
        interrupted = false
    }

    private func interruption(began: Bool, goOn: Bool) {
        guard let player else { return }
        if began {
            guard playing else { return }
            pause()
            interrupted = true
        } else if interrupted {
            interrupted = false
            if goOn { play(player) }
        }
    }

    /// 1×, 1.5×, 2× and around again.
    func nextSpeed() {
        speed = speed < 1.5 ? 1.5 : speed < 2 ? 2 : 1
        UserDefaults.standard.set(speed, forKey: "voice speed")
        player?.rate = speed
    }

    /// Go to a place in it; one that isn't playing starts from there.
    func seek(_ client: TetherClient, _ attachment: Attachment, to seconds: TimeInterval) {
        if let player, fileId == attachment.fileId {
            player.currentTime = seconds
            moved += 1
            return
        }
        load(client, attachment, from: seconds)
    }

    private func load(_ client: TetherClient, _ attachment: Attachment, from: TimeInterval?) {
        if loading == attachment.fileId { return }
        // Other apps' sound stays paused from one to the next.
        letGo()
        let id = attachment.fileId
        fileId = id
        loading = id
        failed = nil
        Task {
            defer { if loading == id { loading = nil } }
            do {
                let sound = try await client.downloadAttachment(attachment: attachment)
                let player = try Self.player(for: sound, mime: attachment.mime)
                // Another was started meanwhile.
                guard fileId == id else { return }
                player.delegate = self
                self.client = client
                if let from { player.currentTime = from }
                self.player = player
                play(player)
            } catch {
                if fileId == id {
                    stop()
                    failed = id
                }
            }
        }
    }

    static func player(for sound: Data, mime: String) throws -> AVAudioPlayer {
        let player = mime.hasPrefix("audio/ogg")
            ? try AVAudioPlayer(data: voiceToCaf(ogg: sound), fileTypeHint: AVFileType.caf.rawValue)
            : try AVAudioPlayer(data: sound)
        player.enableRate = true
        return player
    }

    private func play(_ player: AVAudioPlayer) {
        Self.useSpeaker()
        holding = true
        player.rate = speed
        player.play()
        playing = player.isPlaying
        interrupted = false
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
        letGo()
        guard holding else { return }
        holding = false
        Self.doneWithSpeaker()
    }

    private func letGo() {
        fileId = nil
        player?.stop()
        player = nil
        playing = false
        interrupted = false
    }

    private func finished() {
        if let client, let fileId, let next = following?.after(fileId) { load(client, next, from: nil) } else { stop() }
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in if self.player === player { self.finished() } }
    }
}

struct VoiceMessageView: View {
    let client: TetherClient
    let attachment: Attachment
    /// Where the slider is while you drag it.
    @State private var dragging: TimeInterval?
    private var voice: VoicePlayer { .shared }

    var body: some View {
        let mine = voice.fileId == attachment.fileId
        let playing = mine && voice.playing
        HStack {
            Button(playing ? "Pause" : "Play", systemImage: playing ? "pause.fill" : "play.fill") {
                voice.toggle(client, attachment)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.circle)
            .disabled(voice.loading == attachment.fileId)
            TimelineView(.periodic(from: .now, by: playing ? 0.25 : 60)) { _ in
                let _ = voice.moved
                let length = (mine ? voice.length : nil) ?? attachment.durationMs.map { Double($0) / 1000 } ?? 1
                let at = min(dragging ?? (mine ? voice.position ?? 0 : 0), length)
                VStack(alignment: .leading, spacing: 0) {
                    Slider(value: Binding(get: { at }, set: { dragging = $0 }), in: 0...max(length, 0.1)) { editing in
                        guard !editing, let to = dragging else { return }
                        voice.seek(client, attachment, to: to)
                        dragging = nil
                    }
                    .accessibilityLabel("Where it's at")
                    .frame(maxWidth: 240)
                    HStack(spacing: 0) {
                        Text(voice.failed == attachment.fileId
                            ? "Couldn't play it"
                            : mine || dragging != nil ? "\(clock(at)) / \(clock(length))" : clock(length))
                            .foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        if mine { SpeedButton() }
                    }
                    .monospacedDigit()
                    .font(.caption)
                    // As high with the speed as without it.
                    .frame(maxWidth: 240, minHeight: 24)
                }
            }
        }
        .messageCard()
    }
}

/// How fast the voice message plays; every tap is a step faster, then back.
private struct SpeedButton: View {
    var body: some View {
        let speed = "\(VoicePlayer.shared.speed.formatted())×"
        Button { VoicePlayer.shared.nextSpeed() } label: {
            Text(speed)
                .fontWeight(.semibold)
                .frame(minWidth: 28)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(.quaternary, in: .capsule)
                // Easier to hit than it looks.
                .contentShape(Rectangle().inset(by: -10))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Speed \(speed)")
    }
}

func clock(_ seconds: TimeInterval) -> String {
    let whole = Int(seconds.rounded())
    return String(format: "%d:%02d", whole / 60, whole % 60)
}
