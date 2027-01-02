import AVFoundation
import CallKit
import LiveKit
import PushKit
import SwiftUI

/// One square in the call: a person, or the screen they're sharing.
struct Tile: Identifiable {
    let id: String
    /// "<user>:<device>".
    let identity: String
    let name: String
    let local: Bool
    let screen: Bool
    var video: VideoTrack?
    /// It's on, or they share it. For moments there's no `video` all the same.
    var on = false
    /// In what shape it comes, once that's known.
    var size: CGSize?
    let muted: Bool
    /// Their media arrives but won't decrypt: a wrong or missing key.
    let undecryptable: Bool
    /// Has sound of its own to turn up or down.
    let sound: Bool
    /// What's wrong with their connection to the call, if anything.
    var trouble: String?
    /// How loud they talk, from 0 to 1, by the server's last word about it: there's one every half a second or so.
    var loud = 0.0
    #if DEBUG
    /// For pictures of a call: what a camera or a screen would show.
    var still: UIImage?
    #endif

    var speaking: Bool { loud > 0 }
    var userId: String { String(identity.prefix { $0 != ":" }) }
    /// Whose it is.
    var owner: String { screen && name.hasSuffix("'s screen") ? String(name.dropLast(9)) : name }
}

extension Tile: Equatable {
    /// What there's to see of it. How loud it is changes all the time.
    static func == (a: Tile, b: Tile) -> Bool {
        a.id == b.id && a.identity == b.identity && a.name == b.name && a.local == b.local && a.screen == b.screen
            && a.video === b.video && a.on == b.on && a.size == b.size && a.muted == b.muted
            && a.undecryptable == b.undecryptable && a.sound == b.sound && a.trouble == b.trouble
    }
}

/// A call this iPhone is in.
@MainActor @Observable
final class Call {
    let uuid: UUID
    let conversationId: String
    let title: String
    /// Whose picture to show while nobody else is there.
    let pictureId: String?
    let dm: Bool
    let video: Bool
    /// Joined someone else's call, rather than started one.
    let joined: Bool
    /// Whoever of a group isn't in it.
    let others: Others?
    /// Who is in the call that this iPhone joins, as far as that is known before it has.
    fileprivate(set) var company: [Person] = []
    fileprivate(set) var tiles: [Tile] = []
    fileprivate(set) var status: String?
    /// When someone else was first there: the clock counts from here.
    fileprivate(set) var since: Date?
    /// Tucked away behind the chat, still going.
    var hidden = false
    fileprivate(set) var microphone = true
    /// Hearing nobody.
    fileprivate(set) var deafened = false
    /// The microphone was on when deafening muted it: undeafening turns it back on.
    @ObservationIgnored fileprivate var micBeforeDeafen = false
    fileprivate(set) var camera = false
    fileprivate(set) var speaker: Bool
    fileprivate(set) var callId: String?
    /// This iPhone's connection can't take any video just now.
    fileprivate(set) var tooSlow = false
    /// Whose camera there's something to see of, and whether they get the display.
    private(set) var cameras = Cameras()
    /// What its page keeps while another one is there.
    @ObservationIgnored let page = CallPage()
    /// What there's to watch, once Tether is left.
    @ObservationIgnored let small = SmallWindow()
    @ObservationIgnored fileprivate var room: Room?
    /// Looks after what comes in from `room`.
    @ObservationIgnored fileprivate var incoming: Incoming?
    @ObservationIgnored fileprivate var keys: BaseKeyProvider?
    /// Hear how loud everybody else talks, by their identities, and how loud you do.
    @ObservationIgnored private var voices: [String: (track: RemoteAudioTrack, listening: Listening)] = [:]
    @ObservationIgnored private var mine: Listening?
    @ObservationIgnored fileprivate var someoneCame = false
    @ObservationIgnored fileprivate var over = false
    /// The other side ended it: when they're gone from the room, that's it.
    @ObservationIgnored fileprivate var ended = false
    /// LiveKit is getting the connection back.
    @ObservationIgnored fileprivate var reconnecting = false
    /// Until it has had enough time for that.
    @ObservationIgnored fileprivate var patience: Task<Void, Never>?
    /// It's back, and what goes out is being published again.
    @ObservationIgnored fileprivate var settling: Task<Void, Never>?
    /// The connection was lost for good, and this iPhone is joining again.
    @ObservationIgnored fileprivate var rejoining = false
    /// Been in the room.
    @ObservationIgnored fileprivate var connected = false
    /// The room has got your microphone, and it's on there.
    @ObservationIgnored fileprivate var recording = false
    /// The room has got your camera.
    @ObservationIgnored fileprivate var filming = false
    /// It films you, and not what you're looking at.
    @ObservationIgnored fileprivate var front = true
    /// This iPhone is the one that started it, not finding one going on.
    @ObservationIgnored fileprivate var started = false
    /// Counts who comes and goes, so a wait for someone to come back knows
    /// that it's out of date.
    @ObservationIgnored fileprivate var comings = 0
    @ObservationIgnored fileprivate var undecryptable: Set<String> = []
    /// Everybody who's been there, in the order they came.
    @ObservationIgnored private var came: [String] = []
    /// Find out in what shape others' videos come, by their tiles.
    @ObservationIgnored private var measuring: [String: Measuring] = [:]
    @ObservationIgnored private var eyes = Eyes()
    /// Looks at the cameras again, although nothing has happened.
    @ObservationIgnored private var again: Task<Void, Never>? {
        didSet { oldValue?.cancel() }
    }

    fileprivate init(uuid: UUID, conversation: Conversation, callId: String?, video: Bool, rang: String? = nil) {
        self.uuid = uuid
        conversationId = conversation.id
        title = conversation.title
        pictureId = conversation.pictureId
        dm = conversation.kind == .dm
        self.video = video
        self.callId = callId
        joined = callId != nil
        others = conversation.kind == .dm ? nil : Others(conversation.members)
        speaker = video || UIDevice.current.userInterfaceIdiom == .pad
        status = callId != nil ? Self.joining : dm ? "Calling…" : Self.waiting
        if let callId {
            let known = conversation.ongoingCall.flatMap { $0.callId == callId ? $0.people : nil } ?? []
            company = dm ? conversation.members : Self.whoIsThere(conversation.members, known: known, rang: rang)
        }
        small.onBack = { [weak self] in self?.hidden = false }
    }

    fileprivate static let waiting = "Waiting for others…"
    private static let joining = "Joining…"

    /// On the way into a call that goes on without you so far.
    var joins: Bool { status == Self.joining }

    /// Who of a group is in its call already: those who are `known` to be, and whoever `rang` from there.
    static func whoIsThere(_ members: [Person], known: [Person], rang: String?) -> [Person] {
        // You may be in it as well, with another device.
        let there = known.filter { one in members.contains { $0.userId == one.userId } }
        return there.contains { $0.userId == rang } ? there : members.filter { $0.userId == rang } + there
    }

    /// Nobody else is here. While reconnecting the room itself is empty, so
    /// go by what's on screen.
    fileprivate var alone: Bool {
        if let room, !reconnecting, !rejoining { return room.remoteParticipants.isEmpty }
        return tiles.allSatisfy(\.local)
    }

    /// Rebuild the tiles from the room as it is now.
    fileprivate func refresh() {
        defer {
            small.show(tiles)
            look()
            // Whoever joins learns who's there as they get in.
            if let others, !joined || tiles.contains(where: \.local) {
                others.look(there: Set(tiles.filter { !$0.local }.map(\.userId)))
            }
        }
        if reconnecting || rejoining {
            if rejoining {
                voices = [:]
                measure([:])
            }
            // Everyone stays on screen until it's known who is still there,
            // but their videos are gone with the old connection.
            tiles = tiles.filter { !$0.screen }.map { tile in
                var tile = tile
                if !tile.local || rejoining { tile.video = nil }
                tile.loud = 0
                return tile
            }
            return
        }
        guard let room else { return }
        var there: [Tile] = []
        var videos: [String: RemoteVideoTrack] = [:]
        func add(_ participant: Participant, local: Bool) {
            guard let identity = participant.identity?.stringValue else { return }
            func publication(_ source: Track.Source) -> TrackPublication? { participant.sends.first { $0.source == source } }
            let given = participant.name ?? ""
            let name = local ? "You" : given.isEmpty ? identity : given
            let voice = publication(.microphone)
            let camera = publication(.camera)
            let broken = undecryptable.contains(identity)
            let films = camera?.isMuted == false
            let filmed = films ? camera?.track as? VideoTrack : nil
            videos[identity] = filmed as? RemoteVideoTrack
            let trouble: String? = switch participant.connectionQuality {
            case .poor: "Weak connection"
            case .lost: "Connection lost"
            default: nil
            }
            there.append(Tile(
                id: identity, identity: identity, name: name, local: local, screen: false, video: filmed, on: films,
                // Of somebody's camera only its sender's word is known before that, and a phone always says that it's
                // lying on its side.
                size: local ? Self.size((filmed as? LocalVideoTrack)?.capturer.dimensions) : measuring[identity]?.size(of: filmed),
                muted: voice == nil || voice?.isMuted == true, undecryptable: broken, sound: !local,
                trouble: trouble, loud: participant.isSpeaking && voice?.isMuted == false ? max(Heard.said(participant.audioLevel), 0.3) : 0
            ))
            if let screen = publication(.screenShareVideo) {
                let id = identity + "/screen"
                let video = screen.track as? VideoTrack
                videos[id] = video as? RemoteVideoTrack
                there.append(Tile(
                    id: id, identity: identity, name: local ? "Your screen" : "\(name)'s screen",
                    local: local, screen: true, video: video, on: true,
                    // Computers say of every screen that it's as wide as most displays are, also of a window.
                    size: local ? Self.size(video?.dimensions ?? screen.dimensions) : measuring[id]?.size(of: video),
                    muted: false, undecryptable: broken, sound: !local && publication(.screenShareAudio)?.track != nil
                ))
            }
        }
        let others = room.remoteParticipants.values.sorted { ($0.joinedAt ?? .distantPast) < ($1.joinedAt ?? .distantPast) }
        inTheirOrder(others, &came) { $0.identity?.stringValue }.forEach { add($0, local: false) }
        add(room.localParticipant, local: true)
        measure(videos)
        tiles = there
        listen(room)
    }

    // MARK: What there's to see

    private static func size(_ size: Dimensions?) -> CGSize? {
        guard let size, size.width > 0, size.height > 0 else { return nil }
        return CGSize(width: CGFloat(size.width), height: CGFloat(size.height))
    }

    /// Each of these is there now. The same one after it was off begins anew: a phone may have been turned meanwhile.
    private func measure(_ videos: [String: RemoteVideoTrack]) {
        for (id, before) in measuring where videos[id] !== before.video {
            before.stop()
            measuring[id] = nil
        }
        for (id, video) in videos where measuring[id] == nil {
            measuring[id] = Measuring(video) { [weak self] in self?.refresh() }
        }
    }

    /// Whose cameras there's something to see of just now, and which screens.
    private func look() {
        var others = tiles.filter { !$0.local && !$0.screen }.map { Eyes.Eye(id: $0.id, shape: $0.shape, on: $0.on && !$0.undecryptable) }
        // Of whoever is known to be there nothing else is known yet.
        if others.isEmpty, joins { others = company.map { Eyes.Eye(id: $0.userId, shape: nil, on: false) } }
        let screens = tiles.filter { !$0.local && $0.screen }.map {
            Eyes.Eye(id: $0.id, shape: $0.shape, on: true, waits: $0.undecryptable ? 0 : 1.5, usual: 9 / 16)
        }
        // There's room for yours before it has started.
        let yours = tiles.first { $0.local && !$0.screen }?.shape ?? cameras.shapes[CallMate.yours] ?? Self.usual
        let now = ProcessInfo.processInfo.systemUptime
        let found = eyes.look(
            others, you: Eyes.Eye(id: CallMate.yours, shape: camera ? yours : nil, on: camera), screens: screens,
            lost: reconnecting || rejoining, now: now
        )
        if cameras != found { cameras = found }
        again = found.until.map { until in
            Task { [weak self] in
                guard (try? await Task.sleep(for: .seconds(max(until - now, 0) + 0.01))) != nil else { return }
                self?.look()
            }
        }
    }

    /// The camera turns with what it's in.
    private static var usual: Double {
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        return scene?.interfaceOrientation.isLandscape == true ? 1 / Eyes.upright : Eyes.upright
    }

    // MARK: How loud everybody talks

    /// To everybody who's there now.
    private func listen(_ room: Room) {
        let before = voices
        voices = [:]
        for participant in room.remoteParticipants.values {
            let voice = participant.sends.first { $0.source == .microphone }
            guard let identity = participant.identity?.stringValue, let track = voice?.track as? RemoteAudioTrack else { continue }
            if let known = before[identity], known.track === track {
                voices[identity] = known
            } else {
                let listening = Listening()
                track.add(audioRenderer: listening)
                voices[identity] = (track, listening)
            }
        }
    }

    /// To you, as you're sent.
    fileprivate func listenToYou() {
        if mine != nil { return }
        let listening = Listening()
        AudioManager.shared.add(localAudioRenderer: listening)
        mine = listening
    }

    fileprivate func stopListening() {
        if let mine { AudioManager.shared.remove(localAudioRenderer: mine) }
        (mine, voices, again) = (nil, [:], nil)
        measure([:])
    }

    /// From 0 to 1, just now. If there's no sound to go by, what the server says.
    func loudness(_ identity: String) -> Double {
        guard let tile = tiles.first(where: { $0.identity == identity && !$0.screen }), !tile.muted else { return 0 }
        if tile.local, !microphone { return 0 }
        return (tile.local ? mine : voices[identity]?.listening)?.loudness ?? tile.loud
    }
}

/// Ringing, answering and being in calls, one at a time, through the
/// iPhone's own call screen (CallKit).
@MainActor @Observable
final class Calls: NSObject {
    /// A call ringing on this iPhone. iOS wants it shown the moment a call
    /// push arrives, before Tether has fetched who's calling.
    private struct Ringing {
        let uuid: UUID
        var conversationId: String?
        var callId: String?
        var from = ""
        var caller = "Someone"
        var video = false
        /// Answered before the details were in.
        var answered = false
    }

    private static let ringSeconds = 45.0
    private static let noAnswerSeconds = 60.0
    /// How long a DM's call waits for the other side when their connection drops.
    private static let comeBackSeconds = 90.0
    /// Gone this long without a word that they hung up: say that their connection dropped.
    private static let sayLostSeconds = 3.0
    /// LiveKit's own reconnecting gets this long before Tether joins afresh.
    /// It can't manage by itself when the room is gone (the server restarted).
    private static let reconnectSeconds = 12.0
    /// Once it's back, each of what goes out may take this long to be published again.
    private static let publishSeconds = 5.0
    /// How long to try joining again after losing the call.
    private static let rejoinSeconds = 90.0
    /// Getting in the first time: no more tries after this.
    private static let joinSeconds = 20.0

    private(set) var active: Call?
    /// Something to tell the person, such as "No answer."
    var notice: String?
    /// The same, but it's enough to see it in passing.
    var said: String?
    /// How loud people's voices and shared screens play, by account: set since
    /// the app started, or in earlier calls.
    private var volumes: [String: Double] = [:]

    @ObservationIgnored private unowned let model: AppModel
    @ObservationIgnored private var ringing: Ringing?
    @ObservationIgnored private var starting: [UUID: (Conversation, String?, Bool)] = [:]
    /// The camera, to the other side.
    @ObservationIgnored private var turning: Task<Void, Never>?
    @ObservationIgnored private let provider: CXProvider
    @ObservationIgnored private let controller = CXCallController()
    @ObservationIgnored private let registry = PKPushRegistry(queue: .main)
    @ObservationIgnored private(set) var voipToken: String?

    /// Keep the live connection: a call needs to hear about hang-ups and keys.
    var busy: Bool { active != nil || ringing != nil }

    init(model: AppModel) {
        self.model = model
        let configuration = CXProviderConfiguration()
        configuration.supportsVideo = true
        configuration.maximumCallGroups = 1
        configuration.maximumCallsPerCallGroup = 1
        configuration.supportedHandleTypes = [.generic]
        // Whom you talk to stays out of the Phone app's list, which iCloud syncs.
        configuration.includesCallsInRecents = false
        provider = CXProvider(configuration: configuration)
        super.init()
        WebRTC.addSwitches()
        // CallKit says when the call has the microphone and speaker.
        AudioManager.shared.audioSession.isAutomaticConfigurationEnabled = false
        try? AudioManager.shared.setEngineAvailability(.none)
        provider.setDelegate(self, queue: .main)
        registry.delegate = self
        registry.desiredPushTypes = [.voIP]
        // A headset came or went, or the speaker was chosen on the iPhone's own call screen.
        NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
            let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            let gone = reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue
            Task { @MainActor [weak self] in
                guard let self else { return }
                // iOS forgets the speaker when a headset takes over.
                if gone, let active { applySpeaker(active) }
                watchEar()
            }
        }
        for (name, returning) in [(UIApplication.willEnterForegroundNotification, true), (UIApplication.didEnterBackgroundNotification, false)] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Shown.returning = returning }
            }
        }
    }

    // MARK: Starting and joining

    /// Start a call, or join `callId`.
    func start(_ conversation: Conversation, callId: String? = nil, video: Bool) {
        if let active {
            // One call at a time: show the one going on.
            active.hidden = false
            if active.conversationId != conversation.id { said = "Leave the current call first." }
            return
        }
        #if DEBUG
        // UI tests and pictures: the call's screen, with nothing behind it.
        if let scene = ProcessInfo.processInfo.environment["TETHER_TEST_CALL"] {
            active = .pretended(scene, conversation, video: video)
            return
        }
        #endif
        if let ringing, ringing.callId != nil, ringing.callId == callId {
            controller.request(CXTransaction(action: CXAnswerCallAction(call: ringing.uuid))) { _ in }
            return
        }
        Task {
            // Without the microphone you can still listen and watch.
            _ = await AVAudioApplication.requestRecordPermission()
            if video { _ = await AVCaptureDevice.requestAccess(for: .video) }
            guard active == nil else { return }
            let uuid = UUID()
            starting[uuid] = (conversation, callId, video)
            let action = CXStartCallAction(call: uuid, handle: CXHandle(type: .generic, value: conversation.title))
            action.isVideo = video
            do { try await controller.request(CXTransaction(action: action)) } catch {
                starting[uuid] = nil
                notice = "Couldn't start the call: \(error.localizedDescription)"
            }
        }
    }

    private func open(uuid: UUID, conversation: Conversation, callId: String?, video: Bool, rang: String? = nil) {
        guard let client = model.client else { return }
        VoicePlayer.stopCurrent()
        let call = Call(uuid: uuid, conversation: conversation, callId: callId, video: video, rang: rang)
        // It may still have to be asked for.
        call.camera = video && [.authorized, .notDetermined].contains(AVCaptureDevice.authorizationStatus(for: .video))
        call.refresh()
        active = call
        model.useChanged()
        model.notifications.clearCalls(conversation.id)
        configureAudio(call)
        client.connect()
        Task {
            do {
                var join: CallJoin?
                if callId == nil {
                    let started = try await client.startCall(conversationId: conversation.id, video: video)
                    call.callId = started.callId
                    call.started = started.started
                    if call.over {
                        // Hung up before it got going.
                        if call.dm || started.started {
                            try? await client.endCall(conversationId: call.conversationId, callId: started.callId, declined: false)
                        }
                        return
                    }
                    join = started
                }
                try await connect(call, join)
            } catch {
                if !call.over {
                    notice = error is TetherError ? error.text : "Couldn't get into the call. Check your connection."
                    finish(call, reason: .failed)
                }
            }
        }
    }

    /// Get into the call the first time, which takes more than one try on a
    /// bad connection.
    private func connect(_ call: Call, _ started: CallJoin?) async throws {
        let until = Date.now.addingTimeInterval(Self.joinSeconds)
        var join = started
        var wait = 1.0
        while true {
            do {
                guard let client = model.client, let callId = call.callId else { throw CancellationError() }
                if let join {
                    try await enter(call, join)
                } else {
                    try await enter(call, client.joinCall(conversationId: call.conversationId, callId: callId))
                }
                break
            } catch {
                if call.over { return }
                // "No" from the server stays "no".
                if let error = error as? TetherError {
                    guard case .Network = error else { throw error }
                }
                if Date.now >= until { throw error }
            }
            await leaveRoom(call)
            try? await Task.sleep(for: .seconds(wait))
            if call.over { return }
            wait = min(wait * 2, 5)
            join = nil
        }
        if call.over { return }
        if call.dm, !call.someoneCame {
            Task {
                try? await Task.sleep(for: .seconds(Self.noAnswerSeconds))
                if !call.over, !call.someoneCame {
                    notice = "No answer."
                    finish(call, reason: .unanswered)
                }
            }
        }
    }

    /// Exactly like the other apps: 32 raw bytes in slot epoch mod 16, never
    /// ratcheted, and nothing unencrypted let through. Never give up on someone
    /// (-1): a few bad frames would end their media for good.
    static func keys(_ key: Data, slot: UInt8) -> BaseKeyProvider {
        let keys = BaseKeyProvider(options: KeyProviderOptions(
            sharedKey: true, ratchetWindowSize: 0, uncryptedMagicBytes: Data(), failureTolerance: -1,
            keyRingSize: 16, discardFrameWhenCryptorNotReady: true
        ))
        keys.setKey(keyData: key, index: Int32(slot))
        return keys
    }

    static func options(_ keys: BaseKeyProvider) -> RoomOptions {
        RoomOptions(
            // The smaller pictures, for small windows and weak connections, as
            // smooth as the big one (default: 15 and 20 frames a second).
            defaultVideoPublishOptions: VideoPublishOptions(simulcastLayers: [
                VideoParameters(dimensions: Dimensions(width: 320, height: 180), encoding: VideoEncoding(maxBitrate: 160_000, maxFps: 30)),
                VideoParameters(dimensions: Dimensions(width: 640, height: 360), encoding: VideoEncoding(maxBitrate: 450_000, maxFps: 30)),
            ]),
            // Fuller than the default (48 kbit/s), and without DTX, which
            // thins quiet speech into comfort noise.
            defaultAudioPublishOptions: AudioPublishOptions(encoding: AudioEncoding(maxBitrate: 64_000), dtx: false),
            adaptiveStream: false, dynacast: true,
            encryptionOptions: EncryptionOptions(keyProvider: keys, encryptionType: .gcm),
            reportRemoteTrackStatistics: true,
            // One connection for both directions, as on the desktop: so the
            // iPhone chooses the way for both. With two, the server chose it
            // for what you hear, sometimes mobile data although there was
            // Wi-Fi, and kept to it when mobile data had gone: silence.
            singlePeerConnection: true
        )
    }

    /// Get into the call's room, with the microphone and camera as they should be.
    private func enter(_ call: Call, _ join: CallJoin) async throws {
        if call.over { return }
        let keys = Self.keys(join.key, slot: join.keyIndex)
        let room = Room(delegate: self, roomOptions: Self.options(keys))
        call.keys = keys
        call.room = room
        call.incoming = Incoming(room)
        call.listenToYou()
        // Whatever was set since the app started stays: not all of it is remembered.
        volumes.merge((try? model.client?.volumes()) ?? [:]) { set, _ in set }
        try await room.connect(url: join.url, token: join.token)
        if call.over {
            await room.disconnect()
            return
        }
        // The keys may have changed while connecting.
        epochChanged(call.conversationId)
        call.connected = true
        call.rejoining = false
        call.reconnecting = false
        if !room.remoteParticipants.isEmpty {
            someoneCame(call)
        } else if call.someoneCame {
            nobodyLeft(call)
        } else {
            showStatus(call)
        }
        if call.over { return }
        if call.microphone { await setMicrophone(call, on: true) }
        startCamera(call)
        applyVolumes()
        call.refresh()
        Task { await lookAfter(call, room) }
    }

    private func showStatus(_ call: Call) {
        call.status = if call.rejoining {
            "Connection lost. Joining again…"
        } else if call.reconnecting {
            "Reconnecting…"
        } else if !call.alone {
            nil
        } else if !call.dm || call.joined || call.someoneCame {
            Call.waiting
        } else {
            "Ringing…"
        }
    }

    /// Everyone else is gone. A group's call goes on; a DM's is over if they
    /// hung up, but not when their connection dropped: they get a while to
    /// come back.
    private func nobodyLeft(_ call: Call) {
        call.comings += 1
        guard call.dm else { return showStatus(call) }
        if call.ended {
            notice = Self.ended(call)
            return finish(call, reason: .remoteEnded, sendEnd: false)
        }
        let coming = call.comings
        func waiting() -> Bool { !call.over && !call.reconnecting && !call.rejoining && call.comings == coming }
        Task {
            try? await Task.sleep(for: .seconds(Self.sayLostSeconds))
            if waiting() { call.status = "They lost their connection. Waiting for them…" }
            try? await Task.sleep(for: .seconds(Self.comeBackSeconds))
            if waiting() {
                notice = "Call ended: they didn't come back."
                finish(call, reason: .remoteEnded)
            }
        }
    }

    /// The connection was lost and LiveKit couldn't get it back: join the
    /// same call again with everything as it was, trying for a while.
    private func rejoin(_ call: Call) async {
        if call.over || call.rejoining { return }
        call.rejoining = true
        showStatus(call)
        let until = Date.now.addingTimeInterval(Self.rejoinSeconds)
        var wait = 1.0
        await leaveRoom(call)
        while !call.over {
            do {
                guard let client = model.client, let callId = call.callId else { throw CancellationError() }
                try await enter(call, client.joinCall(conversationId: call.conversationId, callId: callId))
                return
            } catch {
                if call.over { return }
                await leaveRoom(call)
            }
            if Date.now >= until {
                notice = "The call dropped."
                return finish(call, reason: .failed, sendEnd: false)
            }
            try? await Task.sleep(for: .seconds(wait))
            wait = min(wait * 2, 5)
        }
    }

    /// LiveKit publishes again what goes out. But it forgets what it was at when the connection broke once more, and
    /// nobody would hear you for the rest of the call.
    private func settle(_ call: Call, _ room: Room) {
        call.settling?.cancel()
        call.settling = Task {
            guard (try? await Task.sleep(for: .seconds(Self.publishSeconds))) != nil else { return }
            let out = Set(room.localParticipant.trackPublications.values.map(\.source))
            let silent = call.microphone && !out.contains(.microphone)
            let unseen = call.camera && call.filming && !out.contains(.camera)
            if silent || unseen, call.room === room, !call.reconnecting { Task { await self.rejoin(call) } }
        }
    }

    private func leaveRoom(_ call: Call) async {
        let room = call.room
        call.room = nil
        call.recording = false
        call.filming = false
        call.refresh()
        await room?.disconnect()
    }

    private func someoneCame(_ call: Call) {
        call.comings += 1
        showStatus(call)
        if call.since == nil { call.since = .now }
        if call.someoneCame { return }
        call.someoneCame = true
        // Starts the clock on the iPhone's call screen. In a group that's when you're in the call yourself.
        if call.dm, !call.joined { provider.reportOutgoingCall(with: call.uuid, connectedAt: nil) }
    }

    // MARK: During a call

    func toggleMicrophone() {
        guard let active else { return }
        let on = !active.microphone
        controller.request(CXTransaction(action: CXSetMutedCallAction(call: active.uuid, muted: !on))) { error in
            // CallKit lost track of it: switch the microphone anyway.
            if error != nil { Task { @MainActor in await self.setMicrophone(active, on: on) } }
        }
    }

    /// Hear nobody, and be muted too, as in other call apps; or hear everyone again.
    func toggleDeafened() {
        guard let active else { return }
        active.deafened.toggle()
        applyVolumes()
        if active.deafened {
            active.micBeforeDeafen = active.microphone
            if active.microphone { toggleMicrophone() }
        } else if active.micBeforeDeafen {
            active.micBeforeDeafen = false
            if !active.microphone { toggleMicrophone() }
        }
    }

    private func setMicrophone(_ call: Call, on: Bool) async {
        // Talking means listening too.
        if on, call.deafened {
            call.deafened = false
            call.micBeforeDeafen = false
            applyVolumes()
        }
        if on, AVAudioApplication.shared.recordPermission != .granted {
            call.microphone = false
            notice = "Allow the microphone in Settings to talk."
            return
        }
        call.microphone = on
        call.refresh()
        guard let room = call.room, call.connected, !call.rejoining else { return }
        do {
            try await room.localParticipant.setMicrophone(enabled: on)
            if call.room === room { call.recording = on }
        } catch {
            // Back in the call, it's tried again.
            if !on || call.over || call.room !== room || call.reconnecting || call.rejoining { return }
            call.microphone = false
            notice = "The microphone didn't start."
        }
        call.refresh()
    }

    func toggleCamera() {
        guard let active else { return }
        Task {
            await setCamera(active, on: !active.camera)
            // Nobody holds a video call to their ear.
            if active.camera, !active.speaker { toggleSpeaker() }
        }
    }

    /// It's on, or off, right away as far as the call's page goes, and really once there's a connection for it.
    private func setCamera(_ call: Call, on: Bool) async {
        if on, AVCaptureDevice.authorizationStatus(for: .video) != .authorized, await !AVCaptureDevice.requestAccess(for: .video) {
            call.camera = false
            if !call.over { notice = "Allow the camera in Settings to be seen." }
            return call.refresh()
        }
        call.camera = on
        call.refresh()
        guard let room = call.room, call.connected, !call.rejoining else { return }
        do {
            let camera = try await room.localParticipant.films(on, CameraCaptureOptions(position: call.front ? .front : .back))
            camera?.capturer.delegates.add(delegate: self)
            if call.room === room { call.filming = on }
            if on { turnCamera(call) }
        } catch {
            // Back in the call, it's tried again.
            if !on || call.over || call.room !== room || call.reconnecting || call.rejoining { return }
            call.camera = false
            notice = "The camera didn't start."
        }
        call.refresh()
    }

    /// In the call, for the first time or again: the camera as it's to be. It may have to be asked for, and nothing else
    /// waits for the answer.
    private func startCamera(_ call: Call) {
        Task { if call.camera != call.filming { await setCamera(call, on: call.camera) } }
    }

    /// The same for the microphone. LiveKit publishes it again itself if the room had got it.
    private func startMicrophone(_ call: Call) {
        Task { if call.microphone, !call.recording { await setMicrophone(call, on: true) } }
    }

    /// Film with the other one, also in the next room if the connection is lost.
    func switchCamera() {
        guard let active else { return }
        active.front.toggle()
        turnCamera(active)
    }

    /// One turn after the other, and to where it's to be by then. Before there's a camera, that's only for later.
    private func turnCamera(_ call: Call) {
        turning = Task { [before = turning] in
            await before?.value
            let camera = call.room?.localParticipant.trackPublications.values.first { $0.source == .camera }
            let position: AVCaptureDevice.Position = call.front ? .front : .back
            guard let capturer = (camera?.track as? LocalVideoTrack)?.capturer as? CameraCapturer, capturer.position != position else { return }
            _ = try? await capturer.set(cameraPosition: position)
        }
    }

    func toggleSpeaker() {
        guard let active else { return }
        active.speaker.toggle()
        if active.video { configureAudio(active) }
        applySpeaker(active)
    }

    private func configureAudio(_ call: Call) {
        // In iOS's video mode the sound comes from the speaker, whatever else is
        // asked for: with the earpiece, a video call goes in the voice mode too.
        try? AVAudioSession.sharedInstance().setCategory(
            .playAndRecord, mode: call.video && call.speaker ? .videoChat : .voiceChat, options: [.allowBluetoothHFP, .allowBluetoothA2DP]
        )
    }

    private func applySpeaker(_ call: Call) {
        let session = AVAudioSession.sharedInstance()
        // A headset wins over both the speaker and the earpiece.
        let phone: [AVAudioSession.Port] = [.builtInSpeaker, .builtInReceiver]
        guard session.currentRoute.outputs.allSatisfy({ phone.contains($0.portType) }) else { return }
        try? session.overrideOutputAudioPort(call.speaker ? .speaker : .none)
        watchEar()
    }

    /// While the sound comes from the earpiece, the screen goes dark at the
    /// ear, so the cheek presses nothing.
    private func watchEar() {
        // A voice message does, too.
        if active == nil, VoicePlayer.shared.watchesEar { return }
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        let earpiece = active?.speaker == false && outputs.contains { $0.portType == .builtInReceiver }
        if UIDevice.current.isProximityMonitoringEnabled != earpiece {
            UIDevice.current.isProximityMonitoringEnabled = earpiece
        }
    }

    func volume(_ tile: Tile) -> Double {
        volumes[tile.userId + (tile.screen ? "/screen" : "")] ?? 1
    }

    /// Play somebody, or the sound of the screen they share, this loud, also in the next calls.
    func setVolume(_ tile: Tile, _ volume: Double) {
        let whose = tile.userId + (tile.screen ? "/screen" : "")
        volumes[whose] = volume
        applyVolumes()
        guard let client = model.client else { return }
        Task {
            try? await Task.sleep(for: .milliseconds(500))
            // Unless it's still on its way.
            if volumes[whose] == volume { try? await offMain { try client.rememberVolume(whose: whose, volume: volume) } }
        }
    }

    private func applyVolumes() {
        guard let room = active?.room else { return }
        let deafened = active?.deafened == true
        for participant in room.remoteParticipants.values {
            let user = String((participant.identity?.stringValue ?? "").prefix { $0 != ":" })
            for publication in participant.trackPublications.values {
                guard let track = publication.track as? RemoteAudioTrack else { continue }
                track.volume = deafened ? 0 : volumes[user + (publication.source == .screenShareAudio ? "/screen" : "")] ?? 1
            }
        }
    }

    /// Looks after what comes in, about as often as LiveKit counts it.
    private func lookAfter(_ call: Call, _ room: Room) async {
        var looks = 0
        while !call.over, call.room === room, let incoming = call.incoming {
            try? await Task.sleep(for: .seconds(1))
            if call.over || call.room !== room { return }
            looks += 1
            let care = incoming.look(undecryptable: call.undecryptable)
            if call.tooSlow != care.tooSlow { call.tooSlow = care.tooSlow }
            for news in care.decryption {
                if news.works { call.undecryptable.remove(news.identity) } else { call.undecryptable.insert(news.identity) }
            }
            // Now and then also in case LiveKit has kept something to itself.
            if !care.decryption.isEmpty || looks.isMultiple(of: 3) { call.refresh() }
        }
    }

    // MARK: Whoever of a group isn't there

    /// Have it ring where they are.
    func ring(_ who: Missing) {
        guard let call = active, let others = call.others, others.ring(who.id, fromHere: true) else { return }
        Task {
            // Just started, it has no id yet.
            while call.callId == nil, !call.over { try? await Task.sleep(for: .milliseconds(50)) }
            guard let callId = call.callId, !call.over, let client = model.client else { return }
            do { try await client.ring(conversationId: call.conversationId, callId: callId, userId: who.id) } catch {
                others.stop(who.id)
                if !call.over { notice = "Couldn't ring \(who.name): \(error.text)" }
            }
        }
    }

    /// If that's the call this device is in.
    private func others(_ conversationId: String, _ callId: String) -> Others? {
        guard let active, active.conversationId == conversationId, active.callId == callId else { return nil }
        return active.others
    }

    // MARK: Ending

    func hangUp() {
        guard let active else { return }
        controller.request(CXTransaction(action: CXEndCallAction(call: active.uuid))) { error in
            // CallKit lost track of it: end it anyway.
            if error != nil { Task { @MainActor in self.finish(active, reason: .failed) } }
        }
    }

    /// With how long it went on, if it got going.
    private static func ended(_ call: Call) -> String {
        guard let since = call.since else { return "Call ended." }
        let seconds = max(0, Int(Date.now.timeIntervalSince(since)))
        let long = Duration.seconds(seconds)
        return "Call ended · " + long.formatted(.time(pattern: seconds < 3600 ? .minuteSecond : .hourMinuteSecond))
    }

    /// Leave; in a DM, or as the last one out, tell the others it's over.
    /// With a `reason`, it wasn't the person hanging up, so CallKit hears it.
    private func finish(_ call: Call, reason: CXCallEndedReason?, sendEnd: Bool = true) {
        if call.over { return }
        // Who never got into someone else's call can't tell who's there.
        let alone = call.alone && (call.started || call.connected)
        call.over = true
        call.others?.over()
        call.stopListening()
        call.small.close()
        if active === call { active = nil }
        watchEar()
        if let reason { provider.reportCall(with: call.uuid, endedAt: nil, reason: reason) }
        let room = call.room
        let client = model.client
        // Going to the background mustn't cut this short.
        let background = UIApplication.shared.beginBackgroundTask()
        Task {
            await room?.disconnect()
            // Voice messages play normally again.
            if active == nil { try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default) }
            if sendEnd, let callId = call.callId, call.dm || alone {
                try? await client?.endCall(conversationId: call.conversationId, callId: callId, declined: false)
            } else if !call.dm {
                // The list says who's still in it.
                client?.leftCall(conversationId: call.conversationId)
            }
            model.callFinished()
            UIApplication.shared.endBackgroundTask(background)
        }
    }

    // MARK: What Tether hears

    func heard(_ event: Event) {
        switch event {
        case .ring(let conversationId, let callId, let from, let video):
            ring(conversationId, callId, from, video)
        case .callHandled(let callId):
            if ringing?.callId == callId { stopRinging(.answeredElsewhere) }
        case .callEnded(_, let callId, let declined):
            if ringing?.callId == callId { missed(.remoteEnded) }
            if let active, active.callId == callId {
                active.ended = true
                if active.alone || (active.dm && active.rejoining) {
                    notice = declined ? "Declined." : Self.ended(active)
                    finish(active, reason: .remoteEnded, sendEnd: false)
                }
            }
        case .rung(let conversationId, let callId, let userIds):
            // By somebody else who's in the call, or by you on another device.
            if let others = others(conversationId, callId) { userIds.forEach { _ = others.ring($0, fromHere: false) } }
        case .turnedDown(let conversationId, let callId, let userId):
            if others(conversationId, callId)?.turnedDown(userId) == true, let name = try? model.client?.person(userId: userId).username {
                said = "\(name) declined."
            }
        case .epochChanged(let conversationId, _):
            epochChanged(conversationId)
        case .conversationsChanged:
            // Somebody joined the group, or left it.
            if let active, let others = active.others, let now = try? model.client?.conversation(conversationId: active.conversationId) {
                others.look(members: now.members)
            }
        default:
            break
        }
    }

    /// The conversation's keys changed: the call switches to the new key.
    private func epochChanged(_ conversationId: String) {
        guard let active, active.conversationId == conversationId, let callId = active.callId, let keys = active.keys,
              let key = try? model.client?.callKey(conversationId: conversationId, callId: callId)
        else { return }
        keys.setKey(keyData: key.key, index: Int32(key.keyIndex))
    }

    private func ring(_ conversationId: String, _ callId: String, _ from: String, _ video: Bool) {
        guard let client = model.client, let conversation = try? client.conversation(conversationId: conversationId) else { return }
        let person = (try? client.person(userId: from).username) ?? "Someone"
        let caller = conversation.kind == .group ? "\(person) in \(conversation.title)" : person
        if let active {
            // Calling each other at once makes one call of it (the core's `start_call`).
            let same = active.callId == nil ? active.conversationId == conversationId : active.callId == callId
            if !same {
                model.notifications.missedCall(conversationId, callId, from: from, "Called while you were in a call", video: video)
            }
            return
        }
        if ringing?.callId == callId { return }
        if ringing?.callId != nil { stopRinging(.unanswered) }

        // A push may have started the ringing already.
        let pushed = ringing
        let uuid = pushed?.uuid ?? UUID()
        ringing = Ringing(uuid: uuid, conversationId: conversationId, callId: callId, from: from, caller: caller, video: video)
        let update = Self.update(caller, video: video)
        model.notifications.clearRing(conversationId)
        if let pushed {
            provider.reportCall(with: uuid, updated: update)
            if pushed.answered { answer() }
        } else {
            provider.reportNewIncomingCall(with: uuid, update: update) { error in
                guard error != nil else { return }
                // Silenced by a Focus, for one.
                Task { @MainActor in
                    guard self.ringing?.uuid == uuid else { return }
                    self.missed(nil)
                }
            }
        }
        Task {
            try? await Task.sleep(for: .seconds(Self.ringSeconds))
            guard ringing?.uuid == uuid else { return }
            missed(.unanswered)
        }
    }

    private static func update(_ caller: String, video: Bool) -> CXCallUpdate {
        let update = CXCallUpdate()
        update.remoteHandle = CXHandle(type: .generic, value: caller)
        update.localizedCallerName = caller
        update.hasVideo = video
        update.supportsHolding = false
        update.supportsGrouping = false
        update.supportsUngrouping = false
        update.supportsDTMF = false
        return update
    }

    /// Nobody answered. Without a `reason` it never got to ring.
    private func missed(_ reason: CXCallEndedReason?) {
        guard let ringing else { return }
        if let conversationId = ringing.conversationId, let callId = ringing.callId {
            let text = ringing.video ? "Missed video call" : "Missed call"
            model.notifications.missedCall(conversationId, callId, from: ringing.from, text, video: ringing.video)
        }
        if let reason { stopRinging(reason) } else { self.ringing = nil }
    }

    private func stopRinging(_ reason: CXCallEndedReason) {
        guard let ringing else { return }
        self.ringing = nil
        provider.reportCall(with: ringing.uuid, endedAt: nil, reason: reason)
        model.callFinished()
    }

    private func answer() {
        guard let ringing, let conversationId = ringing.conversationId, let callId = ringing.callId else {
            self.ringing?.answered = true
            return
        }
        self.ringing = nil
        guard let conversation = try? model.client?.conversation(conversationId: conversationId) else {
            provider.reportCall(with: ringing.uuid, endedAt: nil, reason: .failed)
            return
        }
        open(uuid: ringing.uuid, conversation: conversation, callId: callId, video: ringing.video, rang: ringing.from)
    }
}

// MARK: - CallKit (on the main queue)

extension Calls: CXProviderDelegate {
    nonisolated func providerDidReset(_ provider: CXProvider) {
        MainActor.assumeIsolated {
            ringing = nil
            if let active { finish(active, reason: nil) }
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXStartCallAction) {
        MainActor.assumeIsolated {
            guard let (conversation, callId, video) = starting.removeValue(forKey: action.callUUID) else {
                action.fail()
                return
            }
            open(uuid: action.callUUID, conversation: conversation, callId: callId, video: video)
            action.fulfill()
            provider.reportCall(with: action.callUUID, updated: Self.update(conversation.title, video: video))
            provider.reportOutgoingCall(with: action.callUUID, startedConnectingAt: nil)
            if callId != nil || conversation.kind != .dm { provider.reportOutgoingCall(with: action.callUUID, connectedAt: nil) }
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
        MainActor.assumeIsolated {
            guard ringing?.uuid == action.callUUID else {
                action.fail()
                return
            }
            answer()
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        MainActor.assumeIsolated {
            if let ringing, ringing.uuid == action.callUUID {
                self.ringing = nil
                if let conversationId = ringing.conversationId, let callId = ringing.callId, let client = model.client {
                    let background = UIApplication.shared.beginBackgroundTask()
                    Task {
                        try? await client.endCall(conversationId: conversationId, callId: callId, declined: true)
                        model.callFinished()
                        UIApplication.shared.endBackgroundTask(background)
                    }
                }
            } else if let active, active.uuid == action.callUUID {
                finish(active, reason: nil)
            }
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
        MainActor.assumeIsolated {
            if let active, active.uuid == action.callUUID { Task { await setMicrophone(active, on: !action.isMuted) } }
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, didActivate audioSession: AVAudioSession) {
        MainActor.assumeIsolated {
            try? AudioManager.shared.setEngineAvailability(.default)
            if let active { applySpeaker(active) }
        }
    }

    nonisolated func provider(_ provider: CXProvider, didDeactivate audioSession: AVAudioSession) {
        try? AudioManager.shared.setEngineAvailability(.none)
    }
}

// MARK: - Call pushes (on the main queue)

extension Calls: PKPushRegistryDelegate {
    nonisolated func pushRegistry(_ registry: PKPushRegistry, didUpdate credentials: PKPushCredentials, for type: PKPushType) {
        MainActor.assumeIsolated {
            voipToken = credentials.token.hex
            model.registerPush()
        }
    }

    nonisolated func pushRegistry(_ registry: PKPushRegistry, didInvalidatePushTokenFor type: PKPushType) {
        MainActor.assumeIsolated {
            voipToken = nil
            model.registerPush()
        }
    }

    /// iOS stops an app that doesn't report a call for each of these.
    nonisolated func pushRegistry(
        _ registry: PKPushRegistry, didReceiveIncomingPushWith payload: PKPushPayload, for type: PKPushType,
        completion: @escaping () -> Void
    ) {
        MainActor.assumeIsolated {
            // Already ringing (Tether was connected) or on a call: reporting
            // it again changes nothing.
            let known = ringing?.uuid ?? active?.uuid
            let uuid = known ?? UUID()
            if known == nil {
                ringing = Ringing(uuid: uuid)
                // From here on the notification extension leaves it to the app.
                model.useChanged()
            }
            provider.reportNewIncomingCall(with: uuid, update: Self.update("Tether", video: false)) { _ in completion() }
            Task {
                await model.wake(connect: true)
                // Unless it was the extension that heard of the call, a moment ago.
                if ringing?.uuid == uuid, ringing?.callId == nil, let event = try? model.client?.ringing() { heard(event) }
                // Its details arrive as an event, just behind the sync.
                try? await Task.sleep(for: .seconds(1))
                // Over already, or from someone who can't ring you.
                if let ringing, ringing.uuid == uuid, ringing.callId == nil { stopRinging(.remoteEnded) }
            }
        }
    }
}

// MARK: - The call's room

/// In front of a camera: nothing that it sees gets through.
private final class Lid: NSObject, VideoProcessor {
    static let on = Lid()
    func process(frame: VideoFrame) -> VideoFrame? { nil }
}

extension LocalParticipant {
    /// Your camera goes on, or off. LiveKit makes its pictures black before it stops it, which takes a moment: everybody else
    /// would see those.
    @discardableResult
    func films(_ on: Bool, _ options: CameraCaptureOptions? = nil) async throws -> LocalVideoTrack? {
        let camera = trackPublications.values.first { $0.source == .camera }
        (camera?.track as? LocalVideoTrack)?.processor = on ? nil : Lid.on
        return try await setCamera(enabled: on, captureOptions: options)?.track as? LocalVideoTrack
    }
}

extension Calls: VideoCapturerDelegate {
    /// You turned your phone, or the camera: the room for your picture changes with it.
    nonisolated func capturer(_ capturer: VideoCapturer, didUpdate dimensions: Dimensions?) {
        Task { @MainActor in active?.refresh() }
    }
}

extension Calls: RoomDelegate {
    private nonisolated func changed(_ room: Room, _ change: @escaping @MainActor (Call) -> Void = { _ in }) {
        Task { @MainActor in
            guard let active, active.room === room, !active.over else { return }
            change(active)
            active.refresh()
        }
    }

    nonisolated func room(_ room: Room, participantDidConnect participant: RemoteParticipant) {
        changed(room) { self.someoneCame($0) }
    }

    nonisolated func room(_ room: Room, participantDidDisconnect participant: RemoteParticipant) {
        changed(room) { call in
            if let identity = participant.identity?.stringValue { call.undecryptable.remove(identity) }
            // A full reconnect starts with LiveKit saying that everyone
            // left; who's really gone shows once it's done.
            if !call.reconnecting, !call.rejoining, room.remoteParticipants.isEmpty { self.nobodyLeft(call) }
        }
    }

    nonisolated func roomIsReconnecting(_ room: Room) {
        changed(room) { call in
            if call.reconnecting || call.rejoining { return }
            call.reconnecting = true
            self.showStatus(call)
            call.patience = Task {
                guard (try? await Task.sleep(for: .seconds(Self.reconnectSeconds))) != nil else { return }
                if call.reconnecting, call.room === room { Task { await self.rejoin(call) } }
            }
        }
    }

    nonisolated func roomDidReconnect(_ room: Room) {
        changed(room) { call in
            if call.rejoining { return }
            call.reconnecting = false
            // If it breaks once more, LiveKit gets all of its time again.
            call.patience?.cancel()
            if room.remoteParticipants.isEmpty, call.someoneCame { self.nobodyLeft(call) } else { self.showStatus(call) }
            self.startMicrophone(call)
            self.startCamera(call)
        }
    }

    /// Also when it only took a moment, which `roomDidReconnect` doesn't tell.
    nonisolated func room(_ room: Room, didCompleteReconnectWithMode mode: ReconnectMode) {
        changed(room) { self.settle($0, room) }
    }

    nonisolated func room(_ room: Room, participant: LocalParticipant, didPublishTrack publication: LocalTrackPublication) {
        changed(room) { call in
            Task {
                // Switched off and on while LiveKit was publishing it again, it's there twice, and only one of the two
                // would hear of it the next time.
                let both = participant.trackPublications.values.filter { $0.source == publication.source }
                for case let one as LocalTrackPublication in both.sorted(by: { $0.sid.stringValue < $1.sid.stringValue }).dropFirst() {
                    try? await participant.unpublish(publication: one)
                }
                // Switched off just then, there was nothing to switch off yet.
                switch publication.source {
                case .microphone: if both.count > 1 || !call.microphone { await self.setMicrophone(call, on: call.microphone) }
                case .camera: if both.count > 1 || !call.camera { await self.setCamera(call, on: call.camera) }
                default: break
                }
            }
            if call.settling != nil { self.settle(call, room) }
        }
    }

    nonisolated func room(_ room: Room, participant: Participant, didUpdateConnectionQuality quality: ConnectionQuality) {
        changed(room)
    }

    nonisolated func room(_ room: Room, didUpdateSpeakingParticipants participants: [Participant]) {
        changed(room)
    }

    nonisolated func room(_ room: Room, didDisconnectWithError error: LiveKitError?) {
        changed(room) { call in
            // Joining, the first time or again, reports its own failures.
            if call.rejoining || !call.connected { return }
            switch error?.type {
            // Someone meant it, or this account's device joined from
            // elsewhere (they'd throw each other out forever).
            case .duplicateIdentity, .participantRemoved, .roomDeleted:
                self.notice = "The call dropped."
                self.finish(call, reason: .failed, sendEnd: false)
            default:
                Task { await self.rejoin(call) }
            }
        }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didSubscribeTrack publication: RemoteTrackPublication) {
        changed(room) { call in
            call.incoming?.subscribed(publication, of: participant)
            self.applyVolumes()
        }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didUnsubscribeTrack publication: RemoteTrackPublication) {
        changed(room)
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didUnpublishTrack publication: RemoteTrackPublication) {
        changed(room) { _ in publication.isTakenBack() }
    }

    nonisolated func room(_ room: Room, participant: Participant, trackPublication: TrackPublication, didUpdateIsMuted isMuted: Bool) {
        changed(room)
    }

    nonisolated func room(_ room: Room, trackPublication: TrackPublication, didUpdateE2EEState state: E2EEState) {
        changed(room) { call in
            let owner = room.remoteParticipants.values.first { $0.trackPublications[trackPublication.sid] != nil }
            guard let identity = owner?.identity?.stringValue else { return }
            switch state {
            case .decryption_failed, .missing_key: call.undecryptable.insert(identity)
            case .ok: call.undecryptable.remove(identity)
            default: break
            }
        }
    }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}

#if DEBUG
extension Call {
    /// Looks like a call with whoever is in the chat, for tests and pictures. "ring": nobody is there yet; "join": they are,
    /// but you aren't; "talk" and "share": all of you are, and in the second one the first of them shares a screen; in "soon"
    /// too, but nothing of it has come yet, and in "dark" it's known how large it is, but its first picture never comes. After
    /// that, whose cameras are on, with yours at the end: "talk uw-u" (upright, wide, not at all, upright). At last who of a
    /// group isn't there, or is even being rung: "talk --- -theo,priya". With a capital letter it's no still picture but a
    /// video, in which something moves: "Share Uw". "1" is what most tests are about: a shared screen, or if it's a video
    /// call, all of your cameras.
    ///
    /// More of them, with "|" in between, come one after the other, again and again, for three seconds each or for as long
    /// as they say: "talk uu|0.5 share uu".
    static func pretended(_ scenes: String, _ conversation: Conversation, video: Bool) -> Call {
        let call = Call(uuid: UUID(), conversation: conversation, callId: nil, video: false)
        let all = scenes.split(separator: "|").map { scene in
            let words = scene.split(separator: " ", maxSplits: 1, omittingEmptySubsequences: true).map(String.init)
            return words.count > 1 ? Double(words[0]).map { ($0, words[1]) } ?? (3, String(scene)) : (3, String(scene))
        }
        // To make a video takes a moment.
        for (_, scene) in all { _ = pretended(scene, conversation.members, loud: 0) }
        if scenes == "1" {
            call.pretend(video ? "talk uu" : "share", conversation.members, loud: 0)
        } else {
            call.pretend(all[0].1, conversation.members)
        }
        if all.count > 1 {
            Task { [weak call] in
                var at = 0
                while (try? await Task.sleep(for: .seconds(all[at].0))) != nil, let call {
                    at = (at + 1) % all.count
                    call.pretend(all[at].1, conversation.members)
                }
            }
        }
        return call
    }

    /// It looks like that from now on.
    func pretend(_ scene: String, _ members: [Person], loud: Double = 0.7) {
        let (way, away, now) = Self.pretended(scene, members, loud: loud)
        camera = now.last?.on == true
        switch way {
        case "ring": (status, since) = (dm ? "Ringing…" : Self.waiting, nil)
        case "join": (status, since) = (Self.joining, nil)
        default: (status, since) = (nil, since ?? .now.addingTimeInterval(-83))
        }
        company = members.filter { !away.contains($0.username) && !away.contains("-" + $0.username) }
        tiles = way == "join" ? [] : now
        small.show(tiles)
        look()
        // Whoever joins learns who's there as they get in.
        if way == "join" { return }
        others?.look(there: Set(tiles.filter { !$0.local }.map(\.userId)))
        for person in members where away.contains(person.username) { _ = others?.ring(person.userId, fromHere: true) }
    }

    /// What goes on, who of them is being rung or isn't there, and everybody's tiles, with yours at the end.
    private static func pretended(_ scene: String, _ members: [Person], loud: Double) -> (way: String, away: [String], tiles: [Tile]) {
        let words = scene.split(separator: " ").map(String.init)
        let (way, films) = (words[0].lowercased(), words.count > 1 ? Array(words[1]) : [])
        let away = words.count > 2 ? words[2].split(separator: ",").map(String.init) : []
        let there = way == "ring" ? [] : members.filter { !away.contains($0.username) && !away.contains("-" + $0.username) }
        func tile(_ id: String, _ name: String, _ film: Character?, loud: Double = 0, muted: Bool = false) -> Tile {
            let size: CGSize? = switch film?.lowercased() {
            case "u": CGSize(width: 720, height: 1280)
            case "w": CGSize(width: 1280, height: 720)
            default: nil
            }
            let moves = film?.isUppercase == true
            return Tile(
                id: id, identity: id, name: id == "you" ? "You" : name, local: id == "you", screen: false,
                video: moves ? size.map { Reel.of(name, $0).track } : nil, on: size != nil, size: size, muted: muted, undecryptable: false,
                sound: id != "you", loud: loud, still: moves ? nil : size.map { Reel.still(name, $0) }
            )
        }
        var tiles: [Tile] = []
        for (at, person) in there.enumerated() {
            tiles.append(tile(person.userId, person.username, films.dropLast().dropFirst(at).first, loud: at == 0 ? loud : 0, muted: at == 2))
            guard at == 0, ["share", "soon", "dark"].contains(way) else { continue }
            let (size, moves, soon) = (CGSize(width: 1280, height: 720), words[0] != way, way == "soon")
            tiles.append(Tile(
                id: person.userId + "/screen", identity: person.userId, name: "\(person.username)'s screen", local: false, screen: true,
                video: way == "dark" ? Reel.nothing : moves ? Reel.of("screen", size).track : nil, on: true, size: soon ? nil : size,
                muted: false, undecryptable: false, sound: true, still: moves || soon ? nil : Reel.still("screen", size)
            ))
        }
        return (way, away, tiles + [tile("you", "you", films.last)])
    }

    /// What a camera or a screen would show: a picture that's there for it, or only a ground; and as a video a bar goes
    /// across it, again and again.
    @MainActor
    private final class Reel {
        private static var reels: [String: Reel] = [:]
        private static var stills: [String: UIImage] = [:]
        /// Of which there's never a picture.
        static let nothing = LocalVideoTrack.createBufferTrack(source: .camera)
        let track: LocalVideoTrack

        /// The same one each time.
        static func of(_ name: String, _ size: CGSize) -> Reel {
            let id = "\(name) \(size)"
            if let reel = reels[id] { return reel }
            let reel = Reel(still(name, size), size)
            reels[id] = reel
            return reel
        }

        static func still(_ name: String, _ size: CGSize) -> UIImage {
            let id = "\(name) \(size)"
            if let still = stills[id] { return still }
            let folder = ProcessInfo.processInfo.environment["TETHER_TEST_PICTURES"] ?? ""
            let made = UIImage(contentsOfFile: "\(folder)/\(name).png") ?? UIGraphicsImageRenderer(size: size).image { context in
                UIColor(Hues.of(name).high).setFill()
                context.fill(CGRect(origin: .zero, size: size))
            }
            stills[id] = made
            return made
        }

        private init(_ still: UIImage, _ size: CGSize) {
            track = LocalVideoTrack.createBufferTrack(source: .camera)
            guard let capturer = track.capturer as? BufferCapturer, let picture = still.cgImage else { return }
            let (wide, high) = (Int(size.width), Int(size.height))
            Task.detached {
                _ = try? await capturer.startCapture()
                let began = Date.now
                while true {
                    var made: CVPixelBuffer?
                    CVPixelBufferCreate(nil, wide, high, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &made)
                    if let made {
                        CVPixelBufferLockBaseAddress(made, [])
                        let context = CGContext(
                            data: CVPixelBufferGetBaseAddress(made), width: wide, height: high, bitsPerComponent: 8,
                            bytesPerRow: CVPixelBufferGetBytesPerRow(made), space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
                        )
                        context?.draw(picture, in: CGRect(x: 0, y: 0, width: wide, height: high))
                        context?.setFillColor(CGColor(gray: 1, alpha: 0.5))
                        let part = (Date.now.timeIntervalSince(began) / 2).truncatingRemainder(dividingBy: 1)
                        context?.fill(CGRect(x: part * Double(wide), y: 0, width: 24, height: Double(high)))
                        CVPixelBufferUnlockBaseAddress(made, [])
                        capturer.capture(made)
                    }
                    try? await Task.sleep(for: .milliseconds(33))
                }
            }
        }
    }
}
#endif
