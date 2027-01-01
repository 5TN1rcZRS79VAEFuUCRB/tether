import LiveKit
import Network
import os
import SwiftUI

@MainActor private let takenBack = NSHashTable<TrackPublication>.weakObjects()

extension RemoteTrackPublication {
    /// Whoever sent this doesn't any more. If that happens just as it comes in, LiveKit counts it among what they send all
    /// the same, until there's other news of them: as if their camera were on, though there's nothing to see of them.
    @MainActor
    func isTakenBack() { takenBack.add(self) }
}

extension Participant {
    /// What somebody sends, or you do.
    @MainActor var sends: [TrackPublication] { trackPublications.values.filter { !takenBack.contains($0) } }
}

/// Where the videos of a call are on screen, and how big.
@MainActor
enum Shown {
    fileprivate struct Place: Equatable {
        let video: ObjectIdentifier
        /// In the display's pixels.
        let size: CGSize
        let fit: Bool
        /// There while Tether isn't.
        var overOthers = false
    }

    fileprivate static var places: [UUID: Place] = [:] {
        didSet { changed?() }
    }

    /// Called when one has come into sight, or is shown in another size.
    fileprivate static var changed: (() -> Void)?

    /// Tether is about to be back on screen; until it is, iOS says it's in the
    /// background.
    static var returning = false {
        didSet { if returning { changed?() } }
    }

    private static let small = UUID()

    /// Those whose first picture is waited for: only once it has come there's room for them somewhere.
    static var awaited: Set<ObjectIdentifier> = [] {
        didSet { if awaited != oldValue { changed?() } }
    }

    /// What the small window over other apps shows, if it's there.
    static func inSmallWindow(_ video: (any VideoTrack)?, _ size: CGSize) {
        let place = video.map { Place(video: ObjectIdentifier($0), size: size, fit: true, overOthers: true) }
        if places[small] != place { places[small] = place }
    }

    /// How big it's shown at most, in pixels on the picture's shorter side,
    /// with what's cut off; 0 if nobody sees it.
    static func side(_ video: any VideoTrack) -> CGFloat {
        let away = !returning && UIApplication.shared.applicationState == .background
        let sides = places.values.filter { $0.video == ObjectIdentifier(video) && (!away || $0.overOthers) }.map { place in
            let view = place.size
            guard let picture = video.dimensions, picture.width > 0, picture.height > 0 else { return min(view.width, view.height) }
            let across = view.width / CGFloat(picture.width), down = view.height / CGFloat(picture.height)
            return CGFloat(min(picture.width, picture.height)) * (place.fit ? min(across, down) : max(across, down))
        }
        let side = sides.max() ?? 0
        // Behind other apps the iPhone unpacks no pictures, so the first one wouldn't come either.
        return side == 0 && !away && awaited.contains(ObjectIdentifier(video)) ? 1080 : side
    }
}

/// Finds out in what shape a video comes, with its first picture. LiveKit only knows what its sender said, until one of
/// its own views has shown it: of a phone's camera, always that it's lying on its side.
final class Measuring: NSObject, VideoRenderer, @unchecked Sendable {
    /// LiveKit waits for WebRTC when somebody begins or stops to look.
    private static let queue = DispatchQueue(label: "xyz.t3500000.tether.measuring")
    let video: RemoteVideoTrack
    private let changed: @MainActor () -> Void
    @MainActor private var size: CGSize?
    @MainActor var isAdaptiveStreamEnabled: Bool { false }
    @MainActor var adaptiveStreamSize: CGSize { .zero }

    @MainActor
    init(_ video: RemoteVideoTrack, _ changed: @escaping @MainActor () -> Void) {
        (self.video, self.changed) = (video, changed)
        super.init()
        Shown.awaited.insert(ObjectIdentifier(video))
        Self.queue.async { [self] in video.add(videoRenderer: self) }
    }

    @MainActor
    func stop() {
        Shown.awaited.remove(ObjectIdentifier(video))
        Self.queue.async { [self] in video.remove(videoRenderer: self) }
    }

    /// Of this one, and not of another one that has taken its place.
    @MainActor
    func size(of video: VideoTrack?) -> CGSize? { video === self.video ? size : nil }

    /// WebRTC says so with the first picture, and whenever it's another one.
    func set(size: CGSize) {
        Task { @MainActor in
            if size.width <= 0 || size.height <= 0 || size == self.size { return }
            self.size = size
            Shown.awaited.remove(ObjectIdentifier(video))
            changed()
        }
    }
}

private struct Showing: ViewModifier {
    let video: any VideoTrack
    let fit: Bool
    let told: Bool
    @Environment(\.displayScale) private var scale
    @Environment(\.enlarged) private var enlarged
    @State private var id = UUID()
    @State private var size = CGSize.zero

    private var place: Shown.Place? {
        guard told else { return nil }
        let size = CGSize(width: size.width * scale * enlarged, height: size.height * scale * enlarged)
        return Shown.Place(video: ObjectIdentifier(video), size: size, fit: fit)
    }

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
            .onChange(of: place) { Shown.places[id] = $1 }
            .onAppear { if told { Shown.places[id] = place } }
            .onDisappear { Shown.places[id] = nil }
    }
}

extension View {
    /// This shows a video of the call, which is asked for no bigger than that; or isn't `told`, as it isn't to be seen yet.
    func shows(_ video: any VideoTrack, fit: Bool, told: Bool = true) -> some View {
        modifier(Showing(video: video, fit: fit, told: told))
    }
}

extension EnvironmentValues {
    /// How much what's in here is zoomed in on.
    @Entry var enlarged = 1.0
}

/// The network the iPhone uses, by its name.
struct NetworkInUse {
    private(set) var name: String?

    /// It's this one now, or none for the moment. Says whether it was another
    /// one before.
    mutating func became(_ now: String?) -> Bool {
        guard let now else { return false }
        defer { name = now }
        return name != nil && name != now
    }
}

/// Looks after what comes in during a call, as the core says: videos no bigger
/// than they're shown and than the connection can take, so that the voices come
/// through; and anew what has stopped for good.
@MainActor
final class Incoming {
    private static let log = Logger(subsystem: "xyz.t3500000.tether", category: "calls")
    private let room: Room
    private let watch = CallWatch()
    private let networks = NWPathMonitor()
    private var network = NetworkInUse()
    /// Until the call can go on in another one.
    private var moving: Task<Void, Never>?
    /// LiveKit takes one wish after the other.
    private var asking: Task<Void, Never>?

    /// Those whose videos are hidden, as they can't be decrypted.
    private var undecryptable: Set<String> = []

    init(_ room: Room) {
        self.room = room
        networks.pathUpdateHandler = { [weak self] path in
            MainActor.assumeIsolated {
                // After a moment without any, LiveKit connects anew by itself.
                WebRTC.moved()
                // The one that's used comes first. A VPN goes over one of them.
                let real = path.availableInterfaces.first { $0.type != .other && $0.type != .loopback }
                guard let self, self.network.became(path.status == .satisfied ? real?.name : nil) else { return }
                Self.log.info("in another network")
                self.goOn(atOnce: real?.type == .cellular)
            }
        }
        networks.start(queue: .main)
        Shown.changed = { [weak self] in self?.askForWhatIsShown() }
    }

    deinit {
        networks.cancel()
        moving?.cancel()
    }

    /// On the way out the iPhone goes from Wi-Fi to mobile data, and the server
    /// would go on sending to where it was for up to 12 seconds. On the way in
    /// it's the other way round, and the server may go on over mobile data,
    /// which goes to sleep after a while: 11 seconds of silence then. So the
    /// server is told. (After a moment without any network LiveKit does that
    /// itself.)
    ///
    /// Mobile data is only used when there's nothing better, so that can't
    /// wait. But at the front door, Wi-Fi may still be too weak: until the
    /// server answers there, the call stays where it is.
    private func goOn(atOnce: Bool) {
        moving?.cancel()
        if atOnce { return connectAgain() }
        guard let server = room.connectedUrl.flatMap(URL.init(string:)) else { return connectAgain() }
        let name = network.name
        moving = Task { [weak self] in
            while !Task.isCancelled, self?.network.name == name {
                if await Self.answers(server) {
                    if !Task.isCancelled { self?.connectAgain() }
                    return
                }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    /// Whether the server can be reached the way the iPhone goes now. What it
    /// says doesn't matter.
    nonisolated static func answers(_ server: URL) async -> Bool {
        guard var address = URLComponents(url: server, resolvingAgainstBaseURL: false) else { return false }
        address.scheme = address.scheme == "ws" || address.scheme == "http" ? "http" : "https"
        address.path = "/"
        address.query = nil
        guard let url = address.url else { return false }
        // A connection from before would still go the old way.
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        return await (try? session.data(for: URLRequest(url: url, timeoutInterval: 2))) != nil
    }

    func connectAgain() {
        guard room.connectionState == .connected else { return }
        WebRTC.moved()
        Task { [room] in try? await room.debug_simulate(scenario: .quickReconnect) }
    }

    /// LiveKit has it now, for the first time or once more.
    func subscribed(_ publication: RemoteTrackPublication, of person: RemoteParticipant) {
        guard let track = callTrack(publication, of: person, counters: nil) else { return }
        watch.subscribed(track: track)
        askForWhatIsShown()
    }

    /// What has come into sight can't wait for the next look.
    private func askForWhatIsShown() {
        for person in room.remoteParticipants.values where !undecryptable.contains(person.identity?.stringValue ?? "") {
            for case let publication as RemoteTrackPublication in person.sends {
                guard let video = publication.track as? VideoTrack,
                      let asks = watch.shown(id: publication.sid.stringValue, side: UInt32(Shown.side(video)))
                else { continue }
                Self.log.info("in sight: asking for \(String(describing: asks.size))")
                ask([asks], [asks.id: publication])
            }
        }
    }

    /// Does what there is to do, and says what the call has to know. The videos
    /// of the `undecryptable` are hidden, but still wanted.
    func look(undecryptable: Set<String>) -> CallCare {
        self.undecryptable = undecryptable
        var publications: [String: RemoteTrackPublication] = [:]
        var tracks: [CallTrack] = []
        var pair: IceCandidatePairStatistics?
        for person in room.remoteParticipants.values {
            for case let publication as RemoteTrackPublication in person.sends {
                let statistics = publication.track?.statistics
                let counters = publication.track == nil ? nil : Self.counters(statistics)
                guard let track = callTrack(publication, of: person, counters: counters) else { continue }
                publications[track.id] = publication
                tracks.append(track)
                pair = statistics?.iceCandidatePair.first { $0.id == statistics?.transportStats?.selectedCandidatePairId } ?? pair
            }
        }
        let path = networks.currentPath
        let care = watch.look(
            connection: CallConnection(
                network: path.availableInterfaces.first?.name ?? "", connected: room.connectionState == .connected, saving: path.isConstrained,
                pair: pair?.id ?? "", responsesReceived: pair?.responsesReceived ?? 0, currentRoundTripTime: pair?.currentRoundTripTime ?? 0
            ),
            tracks: tracks
        )

        for note in care.notes { Self.log.info("\(note)") }
        ask(care.asks, publications)
        for publication in care.stopped.compactMap({ publications[$0] }) {
            Task {
                try? await publication.set(subscribed: false)
                try? await Task.sleep(for: .milliseconds(500))
                try? await publication.set(subscribed: true)
            }
        }
        return care
    }

    private func ask(_ asks: [CallAsk], _ publications: [String: RemoteTrackPublication]) {
        if asks.isEmpty { return }
        asking = Task { [before = asking] in
            await before?.value
            for ask in asks {
                guard let publication = publications[ask.id] else { continue }
                // Each of these tells the server all of them, if it's new.
                if let size = ask.size {
                    try? await publication.set(videoQuality: size == .low ? .low : size == .medium ? .medium : .high)
                    // A limit can't be taken back, only be so high that it's none.
                    try? await publication.set(preferredFPS: ask.pictures.map { UInt($0) } ?? UInt(Int32.max))
                }
                try? await publication.set(enabled: ask.size != nil)
            }
        }
    }

    private func callTrack(_ publication: RemoteTrackPublication, of person: RemoteParticipant, counters: CallCounters?) -> CallTrack? {
        guard let identity = person.identity?.stringValue else { return nil }
        let shown = (publication.track as? VideoTrack).map { UInt32(Shown.side($0)) } ?? 0
        return CallTrack(
            id: publication.sid.stringValue, identity: identity, source: Self.source(publication), mimeType: publication.mimeType,
            simulcast: publication.isSimulcasted, width: UInt32(clamping: publication.dimensions?.width ?? 0),
            height: UInt32(clamping: publication.dimensions?.height ?? 0),
            shown: undecryptable.contains(identity) ? nil : shown,
            quiet: publication.isMuted || person.connectionQuality == .lost, counters: counters
        )
    }

    private static func source(_ publication: RemoteTrackPublication) -> CallSource {
        switch publication.source {
        case .camera: .camera
        case .screenShareVideo: .screen
        case .screenShareAudio: .screenSound
        default: .voice
        }
    }

    private static func counters(_ statistics: TrackStatistics?) -> CallCounters {
        let inbound = statistics?.inboundRtpStream.first
        let report = statistics?.remoteOutboundRtpStream.first
        return CallCounters(
            ssrc: UInt32(clamping: inbound?.ssrc ?? 0),
            bytesReceived: inbound?.bytesReceived ?? 0,
            headerBytesReceived: inbound?.headerBytesReceived ?? 0,
            packetsReceived: inbound?.packetsReceived ?? 0,
            packetsLost: inbound?.packetsLost ?? 0,
            framesDecoded: UInt64(inbound?.framesDecoded ?? 0),
            frameWidth: UInt32(clamping: inbound?.frameWidth ?? 0),
            frameHeight: UInt32(clamping: inbound?.frameHeight ?? 0),
            totalSamplesReceived: inbound?.totalSamplesReceived ?? 0,
            concealedSamples: inbound?.concealedSamples ?? 0,
            jitterBufferEmittedCount: inbound?.jitterBufferEmittedCount ?? 0,
            jitterBufferMinimumDelay: inbound?.jitterBufferMinimumDelay ?? 0,
            reportsSent: report?.reportsSent ?? 0,
            reportSentAt: report?.remoteTimestamp ?? 0,
            reportCameAt: (report?.timestamp ?? 0) / 1000
        )
    }
}
