import LiveKit
import Network
import os
import SwiftUI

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
    @Environment(\.displayScale) private var scale
    @Environment(\.enlarged) private var enlarged
    @State private var id = UUID()
    @State private var size = CGSize.zero

    private var place: Shown.Place {
        Shown.Place(video: ObjectIdentifier(video), size: CGSize(width: size.width * scale * enlarged, height: size.height * scale * enlarged), fit: fit)
    }

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
            .onChange(of: place) { Shown.places[id] = $1 }
            .onAppear { Shown.places[id] = place }
            .onDisappear { Shown.places[id] = nil }
    }
}

extension View {
    /// This shows a video of the call, which is asked for no bigger than that.
    func shows(_ video: any VideoTrack, fit: Bool) -> some View {
        modifier(Showing(video: video, fit: fit))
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

/// Which way the call goes, as far as it has been counted.
struct CallWay {
    private var pair = "", at = 0.0, received: UInt64 = 0
    /// The iPhone's own there, and maybe the one a router gave it.
    private var addresses: Set<String> = []
    /// Whether the server sends that way, too. It may go on with another one
    /// for some seconds.
    private(set) var comes = false
    /// Whether one of them has been the iPhone's.
    private var had = false

    /// What's counted before that isn't known to be about this one.
    init(from time: Date = .distantPast) { at = time.timeIntervalSince1970 * 1e6 }

    /// The time is in microseconds. Two tracks may have counted right after each
    /// other, with nothing in between.
    mutating func counted(_ pair: String, at time: Double, from addresses: Set<String>, received: UInt64) {
        let same = pair == self.pair
        guard same ? time >= at + 1e6 : time > at else { return }
        comes = same && received > self.received
        if addresses != self.addresses { had = false }
        (self.pair, at, self.addresses, self.received) = (pair, time, addresses, received)
    }

    /// Whether that's over this one of the iPhone's networks.
    func goes(over network: String, _ own: [String: Set<String>] = Self.addresses()) -> Bool {
        !addresses.isDisjoint(with: own[network] ?? [])
    }

    /// iOS has a network with such a name for each SIM card.
    func goesOverMobileData(_ own: [String: Set<String>] = Self.addresses()) -> Bool {
        own.keys.contains { $0.hasPrefix("pdp_ip") && goes(over: $0, own) }
    }

    /// Whether the iPhone has lost the address it goes from: then nothing gets
    /// through there any more. A way over a relay has none of the iPhone's to
    /// begin with.
    mutating func ended(_ own: [String: Set<String>] = Self.addresses()) -> Bool {
        if own.isEmpty { return false }
        let has = own.keys.contains { goes(over: $0, own) }
        had = had || has
        return had && !has
    }

    /// The iPhone's own, by the names of its networks.
    static func addresses() -> [String: Set<String>] {
        var list: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&list) == 0 else { return [:] }
        defer { freeifaddrs(list) }
        var (found, next) = ([String: Set<String>](), list)
        while let one = next?.pointee {
            next = one.ifa_next
            guard let address = one.ifa_addr else { continue }
            let size = switch Int32(address.pointee.sa_family) {
            case AF_INET: MemoryLayout<sockaddr_in>.size
            case AF_INET6: MemoryLayout<sockaddr_in6>.size
            default: 0
            }
            var text = [CChar](repeating: 0, count: 64)
            guard size > 0, getnameinfo(address, socklen_t(size), &text, socklen_t(text.count), nil, 0, NI_NUMERICHOST) == 0 else { continue }
            found[String(cString: one.ifa_name), default: []].insert(String(cString: text))
        }
        return found
    }
}

/// Looks after what comes in during a call, as the core says: videos no bigger
/// than they're shown and than the connection can take, so that the voices come
/// through; and anew what has stopped for good. Where there's no room for whole
/// voices either, your own goes out smaller, and the others are asked for
/// smaller ones.
@MainActor
final class Incoming {
    private static let log = Logger(subsystem: "xyz.t3500000.tether", category: "calls")
    private let room: Room
    private let watch = CallWatch()
    private lazy var own = OwnSound { [watch, weak room] in
        // LiveKit doesn't say who's there when it had to connect from the start, and publishes the sound right after that.
        _ = watch.joined(others: Self.others(in: room))
        return watch.sound()
    }
    private let networks = NWPathMonitor()
    private var network = NetworkInUse()
    private(set) var way = CallWay()
    /// Until the call can go on in the one in use. Once it was taken there, it
    /// isn't again before the iPhone changes its network.
    private var moving: Task<Void, Never>?
    /// Whether that's because the call's own address is gone.
    private var lost = false
    /// LiveKit takes one wish after the other.
    private var asking: Task<Void, Never>?
    /// The last word to the others, as long as it's on its way.
    private var saying: Task<Void, Never>?

    /// Those whose videos are hidden, as they can't be decrypted.
    private var undecryptable: Set<String> = []

    init(_ room: Room) {
        self.room = room
        networks.pathUpdateHandler = { [weak self] path in
            MainActor.assumeIsolated {
                // After a moment without any, LiveKit connects anew by itself.
                WebRTC.moved()
                guard let self else { return }
                let real = Self.inUse(path)
                if self.network.became(real?.name), let real { self.goOn(over: real) }
                self.keepUp()
            }
        }
        networks.start(queue: .main)
        Shown.changed = { [weak self] in self?.askForWhatIsShown() }
    }

    deinit {
        networks.cancel()
        moving?.cancel()
    }

    /// The network that's used comes first. A VPN goes over one of them.
    private static func inUse(_ path: NWPath) -> NWInterface? {
        path.status == .satisfied ? path.availableInterfaces.first { $0.type != .other && $0.type != .loopback } : nil
    }

    /// On the way out the iPhone goes from Wi-Fi to mobile data, and the server
    /// would go on sending to where it was for some seconds. So it's told at
    /// once. (After a moment without any network LiveKit does that itself.)
    private func goOn(over network: NWInterface) {
        Self.log.info("in another network")
        moving?.cancel()
        moving = nil
        follow()
        // Past a house with a weak Wi-Fi, it has been there all along.
        if network.type == .cellular, !way.goes(over: network.name) || !way.comes { connectAgain() }
    }

    /// On the way in, WebRTC takes the call to a good Wi-Fi by itself, and leaves
    /// it on mobile data when there's only a weak one. Connecting anew would give
    /// up mobile data for that: in front of a house whose Wi-Fi hardly got that
    /// far, nobody heard anybody from then on. But WebRTC doesn't try a Wi-Fi
    /// again that was too weak at first, and mobile data goes to sleep after a
    /// while. So the call is taken there once it's good enough, also one that
    /// began in front of the house.
    ///
    /// When the call's own address is gone, WebRTC goes another way after some
    /// seconds. Connecting anew is faster, but not in a bad network: LiveKit
    /// would soon give up what WebRTC still gets through there, and begin from
    /// the start.
    private func keepUp() {
        let path = networks.currentPath
        guard path.status == .satisfied else { return }
        follow()
        if way.ended() != lost {
            lost.toggle()
            moving?.cancel()
            moving = nil
        }
        guard moving == nil, shouldMove(lost), let network = Self.inUse(path), lost || network.type != .cellular,
              let server = room.connectedUrl.flatMap(URL.init(string:))
        else { return }
        moving = Task { [weak self, lost] in
            while !Task.isCancelled, self?.shouldMove(lost) == true {
                if await Self.carriesCalls(network, to: server, atOnce: lost) {
                    if !Task.isCancelled, self?.shouldMove(lost) == true { self?.connectAgain() }
                    return
                }
                try? await Task.sleep(for: .seconds(1))
            }
            // It has gone there by itself, and may come back.
            if !Task.isCancelled { self?.moving = nil }
        }
    }

    private func shouldMove(_ lost: Bool) -> Bool {
        follow()
        return lost ? way.ended() : way.goesOverMobileData()
    }

    /// Whether the server answers over this network ten times in a row, within
    /// three seconds, without a packet that gets lost or held up. When nobody
    /// hears anybody meanwhile, it's five times, right after each other.
    nonisolated static func carriesCalls(_ network: NWInterface?, to server: URL, atOnce: Bool = false) async -> Bool {
        let secure = !["ws", "http"].contains(server.scheme)
        guard let name = server.host(), let port = NWEndpoint.Port(rawValue: UInt16(clamping: server.port ?? (secure ? 443 : 80)))
        else { return false }
        for _ in 1...(atOnce ? 5 : 10) {
            guard await answers(.hostPort(host: .init(name), port: port), over: network) else { return false }
            if !atOnce { try? await Task.sleep(for: .milliseconds(300)) }
            if Task.isCancelled { return false }
        }
        // Some networks let nobody through but say they do.
        return await answers(server)
    }

    /// Whether there's a connection at once. Where a network is weak, the iPhone
    /// takes another one for that, unless it's told which one it has to be.
    private nonisolated static func answers(_ server: NWEndpoint, over network: NWInterface?) async -> Bool {
        let settings = NWParameters.tcp
        settings.requiredInterface = network
        let connection = NWConnection(to: server, using: settings)
        defer { connection.cancel() }
        let answers = AsyncStream<Bool> { answers in
            connection.stateUpdateHandler = { state in
                switch state {
                case .ready: answers.yield(true)
                case .waiting, .failed, .cancelled: answers.yield(false)
                default: break
                }
            }
            connection.start(queue: .global())
            DispatchQueue.global().asyncAfter(deadline: .now() + 0.4) { answers.yield(false) }
        }
        return await answers.first { _ in true } ?? false
    }

    /// Whether the server can be reached the way the iPhone goes now. What it
    /// says doesn't matter.
    nonisolated static func answers(_ server: URL) async -> Bool { await ask(server, "/") != nil }

    /// Whether the server says that the token's room doesn't exist. One that was
    /// started again knows none of its rooms any more, and LiveKit would go on
    /// asking to be let in.
    nonisolated static func roomIsGone(_ server: URL, _ token: String) async -> Bool {
        guard let answer = await ask(server, "/rtc/validate", token) else { return false }
        return answer.code == 404 && answer.text.contains("room does not exist")
    }

    private nonisolated static func ask(_ server: URL, _ path: String, _ token: String? = nil) async -> (code: Int, text: String)? {
        guard var address = URLComponents(url: server, resolvingAgainstBaseURL: false) else { return nil }
        address.scheme = address.scheme == "ws" || address.scheme == "http" ? "http" : "https"
        address.path = path
        address.query = nil
        guard let url = address.url else { return nil }
        var request = URLRequest(url: url, timeoutInterval: 2)
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        // A connection from before would still go the old way.
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        guard let (data, response) = try? await session.data(for: request), let response = response as? HTTPURLResponse else { return nil }
        return (response.statusCode, String(decoding: data, as: UTF8.self))
    }

    func connectAgain() {
        guard room.connectionState == .connected else { return }
        WebRTC.moved()
        // It takes WebRTC a moment to go another one.
        way = CallWay(from: .now + 3)
        Task { [room] in try? await room.debug_simulate(scenario: .quickReconnect) }
    }

    /// LiveKit has it now, for the first time or once more. Every Tether
    /// encrypts what it sends, so whatever isn't encrypted is refused.
    func subscribed(_ publication: RemoteTrackPublication, of person: RemoteParticipant) -> Bool {
        guard publication.encryptionType != .none else {
            Self.log.warning("somebody sends something that isn't encrypted")
            Task { try? await publication.set(subscribed: false) }
            return false
        }
        guard let track = callTrack(publication, of: person, counters: nil) else { return true }
        watch.subscribed(track: track)
        askForWhatIsShown()
        return true
    }

    /// What has come into sight can't wait for the next look.
    private func askForWhatIsShown() {
        for person in room.remoteParticipants.values where !undecryptable.contains(person.identity?.stringValue ?? "") {
            for case let publication as RemoteTrackPublication in person.trackPublications.values {
                guard let video = publication.track as? VideoTrack,
                      let asks = watch.shown(id: publication.sid.stringValue, side: UInt32(Shown.side(video)))
                else { continue }
                Self.log.info("in sight: asking for \(String(describing: asks.size))")
                ask([asks], [asks.id: publication])
            }
        }
    }

    /// Your sound goes out, or stops. It begins as big as there's room for it.
    func setMicrophone(enabled: Bool, captureOptions: AudioCaptureOptions? = nil) async throws {
        try await WebRTC.$publishing.withValue(own) {
            _ = try await room.localParticipant.setMicrophone(enabled: enabled, captureOptions: captureOptions)
        }
    }

    /// Somebody has come.
    func joined() {
        resize(watch.joined(others: Self.others(in: room)))
    }

    /// One of the others has sent this to everybody.
    func heard(_ word: CallWord, from identity: String) {
        resize(watch.heard(identity: identity, word: word))
    }

    private func resize(_ bits: UInt32?) {
        guard let bits else { return }
        Self.log.info("the own sound gets \(bits) bit/s")
        own.resize(bits)
    }

    /// To everybody else. If it can't go out right away, the next word counts more.
    private func say(_ word: CallWord) {
        saying?.cancel()
        saying = Task { [me = room.localParticipant] in
            do {
                try await me.publish(data: word.payload, options: DataPublishOptions(topic: word.topic, reliable: true))
            } catch {
                Self.log.info("couldn't ask for voices of another size: \(error)")
            }
        }
    }

    private nonisolated static func others(in room: Room?) -> [String] {
        room?.remoteParticipants.values.compactMap { $0.identity?.stringValue } ?? []
    }

    /// Which way the call goes now. LiveKit counts for each track by itself, and
    /// the connection each time as well.
    @discardableResult
    private func follow() -> IceCandidatePairStatistics? {
        let publications = Array(room.localParticipant.trackPublications.values) + room.remoteParticipants.values.flatMap(\.trackPublications.values)
        let ways = publications.compactMap(\.track?.statistics).compactMap { track in
            track.iceCandidatePair.first { $0.id == track.transportStats?.selectedCandidatePairId }.map { (pair: $0, here: track.localIceCandidate) }
        }
        guard let (pair, here) = ways.max(by: { $0.pair.timestamp < $1.pair.timestamp }) else { return nil }
        let addresses = [here?.address, here?.relatedAddress].compactMap { $0 }
        way.counted(pair.id, at: pair.timestamp, from: Set(addresses), received: pair.bytesReceived ?? 0)
        return pair
    }

    /// The connection to the server, and what goes out over it.
    func connection() -> CallConnection {
        let videos = room.localParticipant.trackPublications.values.compactMap(\.track?.statistics).flatMap(\.outboundRtpStream).filter { $0.kind == "video" }
        let pair = follow()
        let path = networks.currentPath
        return CallConnection(
            network: path.availableInterfaces.first?.name ?? "", connected: room.connectionState == .connected, saving: path.isConstrained,
            pair: pair?.id ?? "", responsesReceived: pair?.responsesReceived ?? 0, currentRoundTripTime: pair?.currentRoundTripTime ?? 0,
            others: Self.others(in: room), sound: sound, videoBytesSent: videos.reduce(0) { $0 + ($1.bytesSent ?? 0) + ($1.headerBytesSent ?? 0) },
            availableOutgoingBitrate: pair?.availableOutgoingBitrate ?? 0
        )
    }

    /// Your microphone's, if it can be given another size.
    private var sound: CallSound? {
        guard let published = own.published,
              let publication = room.localParticipant.trackPublications.values.first(where: { $0.source == .microphone })
        else { return nil }
        let statistics = publication.track?.statistics
        let outbound = statistics?.outboundRtpStream.first
        let bits = outbound.flatMap { own.wasTold(before: $0.timestamp) ? $0.targetBitrate : nil } ?? 0
        return CallSound(
            id: publication.sid.stringValue, published: published, targetBitrate: UInt32(clamping: Int(bits)),
            packetsSent: outbound?.packetsSent ?? 0, packetsMissed: statistics?.remoteInboundRtpStream.first?.packetsLost ?? 0
        )
    }

    /// Does what there is to do, and says what the call has to know. The videos
    /// of the `undecryptable` are hidden, but still wanted.
    func look(undecryptable: Set<String>) -> CallCare {
        self.undecryptable = undecryptable
        var publications: [String: RemoteTrackPublication] = [:]
        var tracks: [CallTrack] = []
        for person in room.remoteParticipants.values {
            for case let publication as RemoteTrackPublication in person.trackPublications.values {
                let counters = publication.track.map { Self.counters($0.statistics) }
                guard let track = callTrack(publication, of: person, counters: counters) else { continue }
                publications[track.id] = publication
                tracks.append(track)
            }
        }
        let care = watch.look(connection: connection(), tracks: tracks)
        keepUp()

        for note in care.notes { Self.log.info("\(note)") }
        resize(care.sound)
        if let word = care.word { say(word) }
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
            countedAt: (inbound?.timestamp ?? 0) / 1000,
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
