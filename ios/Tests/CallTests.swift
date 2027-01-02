import AVFoundation
import CryptoKit
import Network
import SwiftUI
import XCTest
import os

@testable import LiveKit
@testable import Tether

/// What comes in during a call: a pretend friend films, through a LiveKit
/// server on this Mac that ios/test.sh starts.
@MainActor
final class CallTests: XCTestCase {
    private static let key = Data(repeating: 7, count: 32)
    private let call = "call-\(UUID().uuidString)"
    private var friend: Room!
    private var room: Room!
    private var incoming: Incoming!
    private var filming: Task<Void, Never>?
    private var looking: Task<Void, Never>?
    private var window: UIWindow!
    /// What `Incoming` has said so far.
    private var said: [CallCare] = []
    /// How often LiveKit has begun to connect anew, and how it did so.
    private var reconnecting = 0
    private var reconnected: [ReconnectMode] = []

    func testAVideoIsNoBiggerThanItsShown() async throws {
        var video = try await callFrom(friendsKey: Self.key)
        show(video, across: 300)
        try await waitFor("the smallest pictures", video) { $0.frameHeight == 180 }
        // Even stretched as far as it may be, the middle one isn't enough for that.
        show(video, across: 1140)
        // A busy Mac looks like a bad line to the server: then the bigger ones wait a while.
        try await waitFor("the biggest pictures", within: 90, video) { $0.frameHeight == 720 }

        // A busy Mac stands still for seconds now and then, the call's server too: once in three has to be quick.
        var back = 0.0
        for _ in 0..<3 {
            // Out of sight, after ten seconds nothing of it comes any more, or a little later.
            show(nil)
            try await Task.sleep(for: .seconds(10))
            var (before, now) = (UInt64.max, pictures(video))
            for _ in 0..<6 where now != before {
                // Five seconds after that the server tells the friend to stop. Not right then: LiveKit may take what
                // it says next for what it said before.
                try await Task.sleep(for: .seconds(4))
                (before, now) = (now, pictures(video))
            }
            XCTAssertEqual(now, before)
            // It's back faster than anybody looks.
            show(video, across: 300)
            let start = Date.now
            try await waitFor("pictures again") {
                // One that has stopped comes anew, as another one, and that's what a call shows then.
                if let another = friendsVideo, another !== video {
                    (video, before) = (another, 0)
                    show(video, across: 300)
                }
                return pictures(video) > before
            }
            back = Date.now.timeIntervalSince(start)
            if back < 3 { break }
        }
        XCTAssertLessThan(back, 3)

        XCTAssertEqual(said.flatMap(\.stopped), [], "nothing stopped by itself")
        XCTAssertEqual(said.flatMap(\.decryption), [CallDecryption(identity: "friend", works: true)])
        XCTAssertFalse(said.contains(where: \.tooSlow), said.flatMap(\.notes).joined(separator: "\n"))
    }

    func testACameraGoesOffWithoutABlackPicture() async throws {
        let video = try await callFrom(friendsKey: Self.key)
        show(video, across: 300)
        let pictures = Pictures()
        video.add(videoRenderer: pictures)
        try await waitFor("the friend's pictures") { pictures.seen.all > 5 }
        try await friend.localParticipant.films(false)
        try await Task.sleep(for: .seconds(1))
        let before = pictures.seen
        XCTAssertEqual(before.black, 0, "of \(before.all)")
        try await friend.localParticipant.films(true)
        try await waitFor("the friend's pictures again") { pictures.seen.all > before.all + 5 }
    }

    func testMediaWithAnotherKeyShows() async throws {
        let video = try await callFrom(friendsKey: Data(repeating: 8, count: 32))
        show(video, across: 300)
        try await waitFor("the warning", within: 40) { self.said.last { !$0.decryption.isEmpty }?.decryption.first?.works == false }
    }

    /// Under somebody's moving picture there's only so much room, and in a drawing nothing else says so.
    func testLongNamesAreCut() {
        func wide(_ name: String) -> Double {
            let tag = AtMost(width: 80) { Text(name).lineLimit(1) }.fixedSize()
            return UIHostingController(rootView: tag).sizeThatFits(in: CGSize(width: 1000, height: 100)).width
        }
        XCTAssertLessThan(wide("al"), 40)
        XCTAssertLessThanOrEqual(wide("somebody with a very long name"), 80)
        XCTAssertGreaterThan(wide("somebody with a very long name"), 50)
    }

    /// The line trembles with what's heard, and not with what the server says about it now and then.
    func testVoicesAreHeardAsTheyCome() async throws {
        // Without a microphone and a loudspeaker: this Mac has none. The app waits for CallKit otherwise.
        let sound = AudioManager.shared
        try sound.setManualRenderingMode(true)
        try sound.setEngineAvailability(.default)
        let own = Listening()
        sound.add(localAudioRenderer: own)
        defer { sound.remove(localAudioRenderer: own) }
        friend = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        try await friend.localParticipant.setMicrophone(enabled: true, captureOptions: .noProcessing)
        room = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await room.connect(url: server, token: token("me"))
        var voice: RemoteAudioTrack?
        try await waitFor("the friend's voice") {
            voice = self.room.remoteParticipants.values.first?.trackPublications.values.first?.track as? RemoteAudioTrack
            return voice != nil
        }
        let theirs = Listening()
        XCTAssertNil(theirs.loudness)
        voice?.add(audioRenderer: theirs)
        try await waitFor("silence") { own.loudness == 0 && theirs.loudness == 0 }

        // Heard also by whoever has turned them down.
        voice?.volume = 0
        filming = hum(in: sound.mixer)
        try await waitFor("a hum") { own.loudness ?? 0 > 0.6 && theirs.loudness ?? 0 > 0.6 }
        filming?.cancel()
        try await waitFor("silence again") { own.loudness == 0 && theirs.loudness == 0 }
    }

    /// Out of the house, from Wi-Fi to mobile data, and home again.
    func testAnotherNetworkShows() {
        var network = NetworkInUse()
        XCTAssertFalse(network.became("en0"), "the first")
        XCTAssertFalse(network.became("en0"), "the same")
        XCTAssertFalse(network.became(nil), "none for a moment")
        XCTAssertFalse(network.became("en0"), "the same as before")
        XCTAssertTrue(network.became("pdp_ip0"), "out of the house")
        XCTAssertFalse(network.became("pdp_ip0"), "just once")
        XCTAssertTrue(network.became("en0"), "home again")
        XCTAssertFalse(network.became(nil), "none for a moment")
        XCTAssertTrue(network.became("pdp_ip0"), "out of the house after that")
    }

    func testTheCallGoesOnInAnotherNetwork() async throws {
        let line = try await Line(to: server)
        let video = try await callFrom(friendsKey: Self.key, over: line)
        show(video, across: 300)
        try await waitFor("pictures", video) { $0.framesDecoded ?? 0 > 0 }
        for time in 1...3 {
            // The second one is a slow one, and the third even more so.
            line.late = Double(time - 1) * 0.4
            let hurried = WebRTC.hurried
            try await connectsAnew("time \(time)", video) { self.incoming.connectAgain() }
            // Else it waits for a path that's gone.
            try await waitFor("time \(time): hurrying") { WebRTC.hurried > hurried }
        }
        // LiveKit does that by itself as well, when a path only seems to be
        // gone. Hurrying then could go on for ever.
        line.late = 0
        let hurried = WebRTC.hurried
        try await connectsAnew("by itself", video) { try await self.room.debug_simulate(scenario: .quickReconnect) }
        XCTAssertEqual(WebRTC.hurried, hurried)
        XCTAssertFalse(reconnected.contains(.full), "nobody had to be connected from the start")
        XCTAssertEqual(said.flatMap(\.stopped), [], "nothing had to be asked for anew")
    }

    /// The network changes, and its path is gone before the server's answer is there.
    func testAnAnswerThatGotLostIsntWaitedFor() async throws {
        let line = try await Line(to: server)
        let video = try await callFrom(friendsKey: Self.key, over: line)
        show(video, across: 300)
        try await waitFor("pictures", video) { $0.framesDecoded ?? 0 > 0 }
        line.late = 1
        let hurried = WebRTC.hurried
        try await connects("the first time") { self.incoming.connectAgain() }
        XCTAssertEqual(WebRTC.hurried, hurried, "there's nowhere else to go yet")
        try await connects("the second time", within: 5) {
            WebRTC.tell(WebRTC.disconnected, about: try XCTUnwrap(WebRTC.latest))
        }
        XCTAssertEqual(WebRTC.hurried, hurried, "there's still nowhere else to go")
        try await waitFor("the answer") { WebRTC.hurried > hurried }
        try await goesOn("after both", video)
        XCTAssertFalse(reconnected.contains(.full), "nobody had to be connected from the start")
    }

    /// The call and its pictures go on after that.
    private func connectsAnew(_ what: String, _ video: RemoteVideoTrack, _ connect: @MainActor () async throws -> Void) async throws {
        try await connects(what, connect)
        try await goesOn(what, video)
    }

    private func connects(_ what: String, within: Int = 30, _ connect: @MainActor () async throws -> Void) async throws {
        // On a busy Mac LiveKit may still be at it by itself.
        try await waitFor("\(what): an end") { self.reconnecting == self.reconnected.count }
        let times = reconnected.count
        try await connect()
        try await waitFor("\(what): the call", within: within) { self.reconnected.count > times }
    }

    private func goesOn(_ what: String, _ video: RemoteVideoTrack) async throws {
        let before = pictures(video)
        try await waitFor("\(what): pictures", video) { UInt64($0.framesDecoded ?? 0) > before + 10 }
    }

    func testACallOnlyHurriesOnceForEachNetwork() {
        var hurry = Hurry()
        func connects(at now: Double) -> Int? {
            hurry.starts()
            return hurry.answered(at: now)
        }
        XCTAssertNil(connects(at: 1), "it's where it was")
        hurry.moved(at: 5)
        hurry.moved(at: 6)
        XCTAssertNil(hurry.answered(at: 7), "that wasn't about connecting")
        // This one's answer gets lost.
        hurry.starts()
        XCTAssertEqual(connects(at: 15), 3, "out of the house")
        XCTAssertNil(connects(at: 15), "the path only seemed to be gone")
        hurry.moved(at: 20)
        XCTAssertNil(connects(at: 30), "that's long ago")
        XCTAssertEqual(hurry.turn, 5)
        hurry.moved(at: 31)
        XCTAssertEqual(connects(at: 31), 6, "home again")
    }

    func testTheServerAnswers() async throws {
        let there = try XCTUnwrap(URL(string: server))
        let answers = await Incoming.answers(there)
        XCTAssertTrue(answers)
        // Nobody's there.
        let nowhere = await Incoming.answers(try XCTUnwrap(URL(string: "ws://127.0.0.1:9")))
        XCTAssertFalse(nowhere)
    }

    func testWebRTCHasOurSwitchesToo() async throws {
        _ = try await callFrom(friendsKey: Self.key)
        XCTAssertTrue(WebRTC.told.hasPrefix("WebRTC-IceHandshakeDtls/Enabled/WebRTC-Audio-Red-For-Opus/Enabled-2/"), WebRTC.told)
    }

    // MARK: The call

    override func setUp() async throws {
        guard ProcessInfo.processInfo.environment["TETHER_TEST_LIVEKIT"] != nil else { throw XCTSkip("no LiveKit server") }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        window = UIWindow(windowScene: scene)
        window.makeKeyAndVisible()
    }

    override func tearDown() async throws {
        filming?.cancel()
        looking?.cancel()
        await friend?.disconnect()
        await room?.disconnect()
        try? AudioManager.shared.setEngineAvailability(.none)
        try? AudioManager.shared.setManualRenderingMode(false)
        window?.isHidden = true
    }

    /// The friend's camera, as it comes to us.
    private func callFrom(friendsKey: Data, over line: Line? = nil) async throws -> RemoteVideoTrack {
        friend = Room(roomOptions: Calls.options(Calls.keys(friendsKey, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        let camera = await RTC.run {
            let source = RTC.createVideoSource(forScreenShare: false)
            let filming = Camera(delegate: source, options: BufferCaptureOptions(dimensions: .h720_169, fps: 15))
            return LocalVideoTrack(name: "camera", source: .camera, capturer: filming, videoSource: source, reportStatistics: false)
        }
        filming = film(try XCTUnwrap(camera.capturer as? BufferCapturer))
        try await friend.localParticipant.publish(videoTrack: camera)
        // LiveKit's server may never pass its largest size on to somebody who comes in the moment that starts.
        try await Task.sleep(for: .seconds(3))

        room = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        incoming = Incoming(room)
        try await room.connect(url: line?.url ?? server, token: token("me"))
        looking = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                said.append(incoming.look(undecryptable: []))
            }
        }
        try await waitFor("the friend's camera") { friendsVideo != nil }
        return try XCTUnwrap(friendsVideo)
    }

    private var server: String { ProcessInfo.processInfo.environment["TETHER_TEST_LIVEKIT"] ?? "" }

    /// As the Tether server makes them, with the key that every LiveKit server
    /// started with --dev knows.
    private func token(_ identity: String) throws -> String {
        let now = Int(Date.now.timeIntervalSince1970)
        let grants: [String: Any] = ["room": call, "roomJoin": true, "canPublish": true, "canSubscribe": true]
        let claims: [String: Any] = ["iss": "devkey", "sub": identity, "nbf": now - 60, "exp": now + 600, "video": grants]
        func part(_ data: Data) -> String {
            data.base64EncodedString().replacing("+", with: "-").replacing("/", with: "_").replacing("=", with: "")
        }
        let head = try part(JSONSerialization.data(withJSONObject: ["alg": "HS256", "typ": "JWT"]))
        let signed = try head + "." + part(JSONSerialization.data(withJSONObject: claims))
        let signature = HMAC<SHA256>.authenticationCode(for: Data(signed.utf8), using: SymmetricKey(data: Data("secret".utf8)))
        return signed + "." + part(Data(signature))
    }

    /// Stripes that wander, 15 times a second.
    private func film(_ capturer: BufferCapturer) -> Task<Void, Never> {
        Task.detached {
            var buffer: CVPixelBuffer?
            CVPixelBufferCreate(nil, 1280, 720, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary] as CFDictionary, &buffer)
            guard let buffer else { return }
            var step = 0
            while !Task.isCancelled {
                CVPixelBufferLockBaseAddress(buffer, [])
                let width = CVPixelBufferGetBytesPerRow(buffer)
                if let pixels = CVPixelBufferGetBaseAddress(buffer) {
                    for row in 0..<720 { memset(pixels + row * width, Int32((row / 8 * 40 + step * 6) % 256), width) }
                }
                CVPixelBufferUnlockBaseAddress(buffer, [])
                capturer.capture(buffer)
                step += 1
                try? await Task.sleep(for: .milliseconds(66))
            }
        }
    }

    /// A low note into the microphone, with a gap now and then, as a voice has them.
    private func hum(in mixer: MixerEngineObserver) -> Task<Void, Never> {
        Task.detached {
            let format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1)!
            var at = 0
            while !Task.isCancelled {
                let piece = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 4_800)!
                piece.frameLength = 4_800
                for sample in 0..<4_800 {
                    piece.floatChannelData![0][sample] = at % 24_000 < 19_200 ? 0.15 * sin(Float(at % 480) / 480 * 4 * .pi) : 0
                    at += 1
                }
                mixer.capture(appAudio: piece)
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    // MARK: What's seen

    /// The video in a window, that many of the display's pixels wide, or nothing. An iPad has fewer of them to a point.
    private func show(_ video: RemoteVideoTrack?, across: CGFloat = 0) {
        let width = across / window.traitCollection.displayScale
        window.rootViewController = if let video {
            UIHostingController(rootView: SwiftUIVideoView(video, layoutMode: .fit).shows(video, fit: true).frame(width: width, height: width * 9 / 16))
        } else {
            UIViewController()
        }
    }

    private var friendsVideo: RemoteVideoTrack? {
        room.remoteParticipants.values.first?.trackPublications.values.first?.track as? RemoteVideoTrack
    }

    private func pictures(_ video: RemoteVideoTrack) -> UInt64 {
        UInt64(video.statistics?.inboundRtpStream.first?.framesDecoded ?? 0)
    }

    private func waitFor(
        _ what: String, within: Int = 30, _ video: RemoteVideoTrack, _ here: @escaping (InboundRtpStreamStatistics) -> Bool
    ) async throws {
        try await waitFor(what, within: within) { video.statistics?.inboundRtpStream.first.map(here) ?? false }
    }

    private func waitFor(_ what: String, within: Int = 30, _ here: () -> Bool) async throws {
        let until = Date.now + TimeInterval(within)
        while !here() {
            if Date.now > until {
                let notes = said.flatMap(\.notes).joined(separator: "\n")
                let video = friendsVideo?.statistics?.inboundRtpStream.first
                XCTFail("\(what) didn't come; \(video?.frameWidth ?? 0)x\(video?.frameHeight ?? 0), \(video?.framesDecoded ?? 0) pictures; \(notes)")
                throw CancellationError()
            }
            try await Task.sleep(for: .milliseconds(100))
        }
    }
}

/// Stands between us and the server. What the server says may take longer to come.
private final class Line: @unchecked Sendable {
    private let listener: NWListener
    private let server: NWEndpoint
    private let queue = DispatchQueue(label: "line")
    private let seconds = OSAllocatedUnfairLock(initialState: 0.0)
    /// How many seconds longer, for whoever connects from now on.
    var late: Double {
        get { seconds.withLock { $0 } }
        set { seconds.withLock { $0 = newValue } }
    }

    var url: String { "ws://127.0.0.1:\(listener.port?.rawValue ?? 0)" }

    init(to server: String) async throws {
        let address = try XCTUnwrap(URLComponents(string: server))
        let port = try XCTUnwrap(address.port.flatMap { NWEndpoint.Port(rawValue: UInt16($0)) })
        self.server = .hostPort(host: NWEndpoint.Host(address.host ?? ""), port: port)
        listener = try NWListener(using: .tcp)
        listener.newConnectionHandler = { [weak self] in self?.take($0) }
        await withCheckedContinuation { ready in
            listener.stateUpdateHandler = { [listener] state in
                guard case .ready = state else { return }
                listener.stateUpdateHandler = nil
                ready.resume()
            }
            listener.start(queue: queue)
        }
    }

    deinit { listener.cancel() }

    private func take(_ phone: NWConnection) {
        let server = NWConnection(to: server, using: .tcp)
        for end in [phone, server] { end.start(queue: queue) }
        Self.pass(from: phone, to: server, late: 0, on: queue)
        Self.pass(from: server, to: phone, late: late, on: queue)
    }

    private static func pass(from: NWConnection, to: NWConnection, late: Double, on queue: DispatchQueue) {
        from.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { data, _, ends, error in
            let over = ends || error != nil
            queue.asyncAfter(deadline: .now() + late) {
                if let data { to.send(content: data, completion: .idempotent) }
                if over { to.cancel() }
            }
            if !over { pass(from: from, to: to, late: late, on: queue) }
        }
    }
}

/// Takes a moment to stop, as every camera does, and films on until it has.
private final class Camera: BufferCapturer, @unchecked Sendable {
    override func stopCapture() async throws -> Bool {
        try? await Task.sleep(for: .seconds(0.3))
        return try await super.stopCapture()
    }
}

/// Counts those that come, and the black ones among them.
private final class Pictures: NSObject, VideoRenderer, @unchecked Sendable {
    private let lock = NSLock()
    private var count = (all: 0, black: 0)
    var seen: (all: Int, black: Int) { lock.withLock { count } }
    @MainActor var isAdaptiveStreamEnabled: Bool { false }
    @MainActor var adaptiveStreamSize: CGSize { .zero }

    func render(frame: VideoFrame) {
        let lightest = frame.toI420()?.withUnsafePlanes { planes in
            (0..<Int(planes.height)).map { planes.dataY[$0 * Int(planes.strideY) + Int(planes.width) / 2] }.max()
        } ?? 0
        lock.withLock {
            count.all += 1
            if lightest < 40 { count.black += 1 }
        }
    }
}

extension CallTests: RoomDelegate {
    nonisolated func room(_ room: Room, didStartReconnectWithMode mode: ReconnectMode) {
        Task { @MainActor in reconnecting += 1 }
    }

    nonisolated func room(_ room: Room, didCompleteReconnectWithMode mode: ReconnectMode) {
        Task { @MainActor in reconnected.append(mode) }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didSubscribeTrack publication: RemoteTrackPublication) {
        Task { @MainActor in incoming.subscribed(publication, of: participant) }
    }
}
