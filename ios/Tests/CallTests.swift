import AVFoundation
import CryptoKit
import LiveKit
import Network
import os
import SwiftUI
import XCTest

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
    /// The friend says how much room they have.
    private var asking: Task<Void, Never>?
    private var window: UIWindow!
    /// What `Incoming` has said so far.
    private var said: [CallCare] = []
    /// How often LiveKit has begun to connect anew, and how it did so.
    private var reconnecting = 0
    private var reconnected: [ReconnectMode] = []
    /// What was said about voices, by whom, and how it was encrypted.
    private var words: [(from: String, word: CallWord, encryption: EncryptionType)] = []
    /// Whose tracks weren't wanted.
    private var refused: [String] = []

    func testAVideoIsNoBiggerThanItsShown() async throws {
        let video = try await callFrom(friendsKey: Self.key)
        show(video, across: 300)
        try await waitFor("the smallest pictures", video) { $0.frameHeight == 180 }
        // Even stretched as far as it may be, the middle one isn't enough for that.
        show(video, across: 1140)
        // A busy Mac looks like a bad line to the server: then the bigger ones wait a while.
        try await waitFor("the biggest pictures", within: 90, video) { $0.frameHeight == 720 }

        // A busy Mac stands still for seconds now and then, the call's server too: once in three has to be quick.
        var back = 0.0
        for _ in 0..<3 {
            // Out of sight, after ten seconds nothing of it comes any more.
            show(nil)
            try await Task.sleep(for: .seconds(13))
            let before = pictures(video)
            try await Task.sleep(for: .seconds(3))
            XCTAssertEqual(pictures(video), before)
            // It's back faster than anybody looks.
            show(video, across: 300)
            let start = Date.now
            try await waitFor("pictures again", video) { UInt64($0.framesDecoded ?? 0) > before }
            back = Date.now.timeIntervalSince(start)
            if back < 3 { break }
        }
        XCTAssertLessThan(back, 3)

        XCTAssertEqual(said.flatMap(\.stopped), [], "nothing stopped by itself")
        XCTAssertEqual(said.flatMap(\.decryption), [CallDecryption(identity: "friend", works: true)])
        XCTAssertFalse(said.contains(where: \.tooSlow))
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
        let sound = try soundWithoutDevices()
        let own = Listening()
        sound.add(localAudioRenderer: own)
        defer { sound.remove(localAudioRenderer: own) }
        friend = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        try await friend.localParticipant.setMicrophone(enabled: true, captureOptions: .noProcessing)
        room = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await room.connect(url: server, token: token("me"))
        let voice = try await theirSound()
        let theirs = Listening()
        XCTAssertNil(theirs.loudness)
        voice.add(audioRenderer: theirs)
        try await waitFor("silence") { own.loudness == 0 && theirs.loudness == 0 }

        // Heard also by whoever has turned them down.
        voice.volume = 0
        filming = hum(in: sound.mixer)
        try await waitFor("a hum") { own.loudness ?? 0 > 0.6 && theirs.loudness ?? 0 > 0.6 }
        filming?.cancel()
        try await waitFor("silence again") { own.loudness == 0 && theirs.loudness == 0 }
    }

    /// The server sends a sound as soon as there's a place for it, and LiveKit only decrypts it once it knows whose it is.
    /// Here it never does.
    func testASoundIsDecryptedBeforeItIsKnownWhoseItIs() async throws {
        try soundWithoutDevices()
        try await friendShares()
        let ready = WebRTC.ready
        room = Room()
        try await room.connect(url: server, token: token("me"))
        let sound = try await theirSound()
        XCTAssertGreaterThan(WebRTC.ready, ready)
        try await isHeard(sound, "decrypted by nobody else")
    }

    /// Where a sound has ended, somebody else's may be the next. LiveKit switches its decryption off.
    func testNoDecryptionIsSwitchedOff() async throws {
        try soundWithoutDevices()
        try await friendShares()
        room = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await room.connect(url: server, token: token("me"))
        let sound = try await theirSound()
        for on in [true, false] {
            room.setE2EEEnabled(on)
            try await isHeard(sound, "LiveKit's switched on: \(on)")
        }
    }

    /// What's played from the very first moment, whosever it is, each time that a sound begins.
    func testASharedSoundDoesNotBeginWithNoise() async throws {
        let sound = try soundWithoutDevices()
        let all = Loudest()
        sound.add(remoteAudioRenderer: all)
        defer { sound.remove(remoteAudioRenderer: all) }
        room = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await room.connect(url: server, token: token("me"))
        var noisy = 0
        for time in 1...5 {
            let shared = try await friendShares()
            try await waitFor("the sound, time \(time)") { all.level > 0.05 }
            try await Task.sleep(for: .seconds(1))
            if all.level > 0.3 { noisy += 1 }
            try await friend.localParticipant.unpublish(publication: shared)
            try await waitFor("its end, time \(time)") { self.room.remoteParticipants.values.allSatisfy(\.trackPublications.isEmpty) }
            try await Task.sleep(for: .milliseconds(500))
            all.forget()
        }
        // Only the moment in which LiveKit's own decryption takes over is left, and that a packet comes just then is rare.
        XCTAssertLessThanOrEqual(noisy, 1)
    }

    /// LiveKit encrypts what's yours only once it's published, and by then the first of it may be on its way. Here it
    /// never does.
    func testASoundIsEncryptedBeforeItGoesOut() async throws {
        let sound = try soundWithoutDevices()
        friend = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        friend.setE2EEEnabled(false)
        filming = hum(in: sound.mixer)
        let sealed = WebRTC.sealed
        let shared = try await friendShares()
        XCTAssertEqual(WebRTC.sealed, sealed + 1)
        room = Room(roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await room.connect(url: server, token: token("me"))
        // Whatever isn't encrypted can't be decrypted either.
        let first = try await theirSound()
        try await isHeard(first, "from the start")
        try await shared.mute()
        try await waitFor("the end of it") { self.room.remoteParticipants.values.contains { $0.trackPublications.values.contains(where: \.isMuted) } }
        try await shared.unmute()
        try await isHeard(first, "switched off and on")
        XCTAssertEqual(WebRTC.sealed, sealed + 1)

        // LiveKit then publishes it by itself.
        try await friend.debug_simulate(scenario: .fullReconnect)
        let again = try await theirSound(after: first)
        XCTAssertEqual(reconnected, [.full])
        XCTAssertEqual(WebRTC.sealed, sealed + 2)
        try await isHeard(again, "in a new connection")
    }

    /// In all of its sizes.
    func testACameraIsEncryptedBeforeItGoesOut() async throws {
        let sealed = WebRTC.sealed
        let video = try await callFrom(friendsKey: Self.key, encryptedByLiveKit: false)
        XCTAssertEqual(WebRTC.sealed, sealed + 1)
        show(video, across: 300)
        try await waitFor("the smallest pictures", video) { $0.frameHeight == 180 && $0.framesDecoded ?? 0 > 20 }
        show(video, across: 1140)
        try await waitFor("the biggest pictures", within: 90, video) { $0.frameHeight == 720 }
        XCTAssertEqual(said.flatMap(\.decryption), [CallDecryption(identity: "friend", works: true)])
    }

    /// Every Tether encrypts what it sends.
    func testWhatIsNotEncryptedIsRefused() async throws {
        let sound = try soundWithoutDevices()
        let all = Loudest()
        sound.add(remoteAudioRenderer: all)
        defer { sound.remove(remoteAudioRenderer: all) }
        room = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        incoming = Incoming(room)
        try await room.connect(url: server, token: token("me"))
        try await friendShares(RoomOptions())
        try await waitFor("the refusal") { self.refused == ["friend"] }
        try await Task.sleep(for: .seconds(2))
        let shared = try XCTUnwrap(room.remoteParticipants.values.first?.trackPublications.values.first)
        XCTAssertNil(shared.track)
        XCTAssertLessThan(all.level, 0.01, "nothing of it was heard")
    }

    /// Somebody's line gets slow while you talk to them, and is quick again.
    func testAVoiceIsAsBigAsThereIsRoomFor() async throws {
        try await talk()
        friendHasRoom(for: 12)
        try await waitFor("the smallest voice") { self.sound?.targetBitrate == 12_000 }
        let small = try await packet()
        // Those who are told all the time what they've done already never settle down.
        let told = said.compactMap(\.sound)
        try await Task.sleep(for: .seconds(6))
        XCTAssertEqual(said.compactMap(\.sound), told)
        XCTAssertEqual(sound?.targetBitrate, 12_000)

        friendHasRoom(for: 64)
        try await waitFor("a bigger voice", within: 90) { self.sound?.targetBitrate ?? 0 >= 32_000 }
        let big = try await packet()
        // Three packets' sound is in each: 30 bytes of it, or at least 80.
        XCTAssertLessThan(small, 150)
        XCTAssertGreaterThan(big, 210)
    }

    /// LiveKit then publishes it by itself, before anybody has looked.
    func testAVoiceStaysSmallInANewConnection() async throws {
        try await talk()
        friendHasRoom(for: 12)
        try await waitFor("the smallest voice") { self.sound?.targetBitrate == 12_000 }
        let before = try XCTUnwrap(sound?.id)
        try await room.debug_simulate(scenario: .fullReconnect)
        try await waitFor("the voice again") { self.sound.map { $0.id != before && $0.targetBitrate > 0 } ?? false }
        XCTAssertEqual(reconnected, [.full])
        // The friend may not have been heard again so far.
        XCTAssertLessThanOrEqual(try XCTUnwrap(sound?.targetBitrate), 20_000)
        try await waitFor("the smallest voice again") { self.sound?.targetBitrate == 12_000 }

        // It has another sender now.
        friendHasRoom(for: 64)
        try await waitFor("a bigger voice", within: 90) { self.sound?.targetBitrate ?? 0 >= 32_000 }
        let big = try await packet()
        XCTAssertGreaterThan(big, 210)
    }

    func testBothSayHowBigVoicesMayBe() async throws {
        try await talk()
        try await waitFor("your word") { self.words.contains { $0.from == "me" } }
        let yours = try XCTUnwrap(words.first { $0.from == "me" })
        XCTAssertEqual(yours.word.topic, "tether.voice")
        let kilobits = try JSONDecoder().decode([String: Int].self, from: yours.word.payload)
        XCTAssertTrue([12, 20, 32, 64].contains(kilobits["voice"]), "\(kilobits)")
        XCTAssertEqual(yours.encryption, .gcm)
        // Nobody has to encrypt it. Of somebody who only listens the server tells the others up to three seconds later, and
        // a stranger's word isn't heard. The app says it again.
        let other = Room()
        try await other.connect(url: server, token: token("other"))
        try await waitFor("the other") { self.room.remoteParticipants.values.contains { $0.identity?.stringValue == "other" } }
        try await say(12, in: other)
        try await waitFor("the other's word") { self.words.contains { $0.from == "other" && $0.encryption == .none } }
        await other.disconnect()
    }

    func testWhatGoesOutIsCounted() async throws {
        try await talk()
        let camera = await LocalVideoTrack.createBufferTrack(
            source: .camera, options: BufferCaptureOptions(dimensions: .h720_169, fps: 15), reportStatistics: true
        )
        filming?.cancel()
        filming = film(try XCTUnwrap(camera.capturer as? BufferCapturer))
        try await room.localParticipant.publish(videoTrack: camera)
        try await waitFor("the camera's bytes") { self.incoming.connection().videoBytesSent > 100_000 }
        let connection = incoming.connection()
        XCTAssertEqual(connection.others, ["friend"])
        XCTAssertFalse(connection.pair.isEmpty)
        XCTAssertGreaterThan(connection.responsesReceived, 0)
        XCTAssertGreaterThan(connection.availableOutgoingBitrate, 100_000)
        // 50 a second, whatever they say.
        let before = try XCTUnwrap(connection.sound)
        try await waitFor("more of the voice") { self.sound?.packetsSent ?? 0 > before.packetsSent + 100 }
        XCTAssertEqual(sound?.packetsMissed, 0)
        let counted = try XCTUnwrap(camera.statistics?.outboundRtpStream.first).timestamp
        XCTAssertEqual(counted / 1e6, Date.now.timeIntervalSince1970, accuracy: 10, "microseconds since 1970")
    }

    func testOnlyWhatIsCountedAfterwardsShowsASoundsNewSize() async throws {
        let own = OwnSound { 64_000 }
        // One earlier: a time that's written in microseconds loses a fraction of one.
        let before = Date.now.timeIntervalSince1970 * 1e6 - 1
        XCTAssertTrue(own.wasTold(before: before))
        own.resize(28_000)
        XCTAssertFalse(own.wasTold(before: before))
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertTrue(own.wasTold(before: Date.now.timeIntervalSince1970 * 1e6))
        XCTAssertNil(own.published, "nobody has published it")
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
        let video = try await callFrom(friendsKey: Self.key)
        show(video, across: 300)
        try await waitFor("pictures", video) { $0.framesDecoded ?? 0 > 0 }
        for time in 1...3 {
            let hurries = try await connectsAnew("time \(time)", video) { self.incoming.connectAgain() }
            XCTAssertTrue(hurries, "time \(time): it waits for a path that's gone")
        }
        // LiveKit does that by itself as well, when a path only seems to be
        // gone. Hurrying then could go on for ever.
        let hurries = try await connectsAnew("by itself", video) {
            try await self.room.debug_simulate(scenario: .quickReconnect)
        }
        XCTAssertFalse(hurries)
        XCTAssertFalse(reconnected.contains(.full), "nobody had to be connected from the start")
        XCTAssertEqual(said.flatMap(\.stopped), [], "nothing had to be asked for anew")
    }

    /// The call and its pictures go on after that. Says whether the path from
    /// before was given up sooner.
    private func connectsAnew(
        _ what: String, _ video: RemoteVideoTrack, _ connect: @MainActor () async throws -> Void
    ) async throws -> Bool {
        // On a busy Mac LiveKit may still be at it by itself.
        try await waitFor("\(what): an end") { self.reconnecting == self.reconnected.count }
        let (times, hurried) = (reconnected.count, WebRTC.hurried)
        try await connect()
        try await waitFor("\(what): the call") { self.reconnected.count > times }
        let before = pictures(video)
        try await waitFor("\(what): pictures", video) { UInt64($0.framesDecoded ?? 0) > before + 10 }
        return WebRTC.hurried > hurried
    }

    func testACallOnlyHurriesOnceForEachNetwork() {
        var hurry = Hurry()
        XCTAssertNil(hurry.starts(at: 1), "it's where it was")
        hurry.moved(at: 5)
        hurry.moved(at: 6)
        XCTAssertEqual(hurry.starts(at: 15), 2, "out of the house")
        XCTAssertNil(hurry.starts(at: 15), "the path only seemed to be gone")
        hurry.moved(at: 20)
        XCTAssertNil(hurry.starts(at: 30), "that's long ago")
        XCTAssertEqual(hurry.turn, 4)
        hurry.moved(at: 31)
        XCTAssertEqual(hurry.starts(at: 31), 5, "home again")
    }

    /// In front of a house, it stays on mobile data, and out of its Wi-Fi's
    /// reach again there's nothing to do.
    func testWhichWayTheCallGoes() {
        var way = CallWay()
        func counted(_ pair: String, _ seconds: Double, _ addresses: Set<String>, _ received: UInt64) {
            way.counted(pair, at: seconds * 1e6, from: addresses, received: received)
        }
        XCTAssertFalse(way.goes(over: "lo0"), "nobody knows")
        counted("a", 1, ["203.0.113.7", "127.0.0.1"], 500)
        XCTAssertTrue(way.goes(over: "lo0"))
        XCTAssertFalse(way.goes(over: "none"))
        XCTAssertFalse(way.comes, "that may have been before")
        counted("a", 2, ["203.0.113.7", "127.0.0.1"], 900)
        XCTAssertTrue(way.comes)
        counted("a", 2.03, ["203.0.113.7", "127.0.0.1"], 900)
        XCTAssertTrue(way.comes, "for another track, right after that")
        counted("a", 3, ["203.0.113.7", "127.0.0.1"], 900)
        XCTAssertFalse(way.comes, "the server sends another way")
        counted("b", 3.2, ["203.0.113.7"], 7000)
        XCTAssertFalse(way.goes(over: "lo0"), "out of the house")
        XCTAssertFalse(way.comes, "nobody knows yet")
        counted("a", 3.1, ["127.0.0.1"], 9000)
        XCTAssertFalse(way.goes(over: "lo0"), "that was before")
        counted("b", 4.2, ["203.0.113.7"], 7001)
        XCTAssertTrue(way.comes)
    }

    /// Mobile data goes to sleep behind the front door, a cable is pulled, or it's another Wi-Fi.
    func testAWayEndsWithItsAddress() {
        var way = CallWay()
        let both: [String: Set<String>] = ["en0": ["192.168.50.2"], "pdp_ip0": ["10.20.0.2"]]
        let house: [String: Set<String>] = ["en0": ["192.168.50.2"]]
        XCTAssertFalse(way.goesOverMobileData(both), "nobody knows")
        XCTAssertFalse(way.ended(both))
        way.counted("a", at: 1e6, from: ["203.0.113.7", "10.20.0.2"], received: 500)
        XCTAssertTrue(way.goesOverMobileData(both))
        XCTAssertFalse(way.ended(both))
        XCTAssertFalse(way.ended([:]), "iOS didn't say")
        XCTAssertTrue(way.ended(house))
        XCTAssertTrue(way.ended(house), "until WebRTC finds another one")
        XCTAssertFalse(way.ended(both), "it's back")

        way.counted("b", at: 2e6, from: ["192.168.50.2"], received: 500)
        XCTAssertFalse(way.goesOverMobileData(both))
        XCTAssertFalse(way.ended(house))
        XCTAssertTrue(way.ended(["en0": ["10.1.1.9"]]), "another Wi-Fi")

        way.counted("c", at: 3e6, from: ["203.0.113.5", "198.51.100.1"], received: 500)
        XCTAssertFalse(way.ended(both), "none of a relay's addresses is the iPhone's")

        // Connected anew.
        way = CallWay(from: .now + 3)
        way.counted("b", at: Date.now.timeIntervalSince1970 * 1e6, from: ["10.20.0.2"], received: 600)
        XCTAssertFalse(way.goesOverMobileData(both), "that was before")
        way.counted("d", at: (Date.now.timeIntervalSince1970 + 4) * 1e6, from: ["10.20.0.2"], received: 600)
        XCTAssertTrue(way.goesOverMobileData(both))
    }

    func testTheCallsWayIsKnown() async throws {
        try await talk()
        try await waitFor("what comes") {
            _ = self.incoming.connection()
            return self.incoming.way.comes
        }
        let list = try XCTUnwrap(if_nameindex())
        defer { if_freenameindex(list) }
        let networks = sequence(first: list) { $0 + 1 }.prefix { $0.pointee.if_index != 0 }.map { String(cString: $0.pointee.if_name) }
        XCTAssertEqual(networks.filter { incoming.way.goes(over: $0) }.count, 1)
    }

    func testANetworkThatCarriesCalls() async throws {
        let there = try XCTUnwrap(URL(string: server)), nobody = try XCTUnwrap(URL(string: "ws://127.0.0.1:9"))
        for atOnce in [false, true] {
            // On a busy Mac, even that may take too long.
            var carries = false
            for _ in 1...10 where !carries { carries = await Incoming.carriesCalls(nil, to: there, atOnce: atOnce) }
            XCTAssertTrue(carries, "it answers each time")
            let nowhere = await Incoming.carriesCalls(nil, to: nobody, atOnce: atOnce)
            XCTAssertFalse(nowhere)
        }
    }

    func testTheServerAnswers() async throws {
        let there = try XCTUnwrap(URL(string: server))
        let answers = await Incoming.answers(there)
        XCTAssertTrue(answers)
        // Nobody's there.
        let nowhere = await Incoming.answers(try XCTUnwrap(URL(string: "ws://127.0.0.1:9")))
        XCTAssertFalse(nowhere)
    }

    /// As the call server answers after it was started again. This Mac's makes every room that somebody wants to get into.
    func testARoomThatIsGoneIsNoticed() async throws {
        let (asked, says) = (OSAllocatedUnfairLock(initialState: ""), OSAllocatedUnfairLock(initialState: ""))
        let listener = try NWListener(using: .tcp)
        defer { listener.cancel() }
        listener.newConnectionHandler = { connection in
            connection.start(queue: .global())
            connection.receive(minimumIncompleteLength: 1, maximumLength: 10_000) { question, _, _, _ in
                asked.withLock { $0 = String(decoding: question ?? Data(), as: UTF8.self) }
                let answer = Data("HTTP/1.1 \(says.withLock { $0 })".utf8)
                connection.send(content: answer, completion: .contentProcessed { _ in connection.cancel() })
            }
        }
        let port: UInt16 = try await withCheckedThrowingContinuation { ready in
            listener.stateUpdateHandler = { [weak listener] state in
                switch state {
                case .ready: ready.resume(returning: listener?.port?.rawValue ?? 0)
                case .failed(let error): ready.resume(throwing: error)
                default: break
                }
            }
            listener.start(queue: .global())
        }
        let there = try XCTUnwrap(URL(string: "ws://127.0.0.1:\(port)"))
        for (answer, isGone) in [
            ("404 Not Found\r\nConnection: close\r\n\r\nrequested room does not exist", true),
            ("200 OK\r\nConnection: close\r\n\r\nsuccess", false),
            // Not from the call server, but from what's in front of it.
            ("404 Not Found\r\nConnection: close\r\n\r\nNot Found", false),
            ("502 Bad Gateway\r\nConnection: close\r\n\r\n", false),
        ] {
            says.withLock { $0 = answer }
            let gone = await Incoming.roomIsGone(there, "a.token")
            XCTAssertEqual(gone, isGone, answer)
        }
        let question = asked.withLock { $0 }
        XCTAssertTrue(question.hasPrefix("GET /rtc/validate HTTP/1.1"), question)
        XCTAssertTrue(question.contains("Authorization: Bearer a.token"), question)

        let known = await Incoming.roomIsGone(try XCTUnwrap(URL(string: server)), try token("me"))
        XCTAssertFalse(known)
        let nowhere = await Incoming.roomIsGone(try XCTUnwrap(URL(string: "ws://127.0.0.1:9")), "a.token")
        XCTAssertFalse(nowhere, "a line that's only bad doesn't say so")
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
        asking?.cancel()
        await friend?.disconnect()
        await room?.disconnect()
        try? AudioManager.shared.setEngineAvailability(.none)
        try? AudioManager.shared.setManualRenderingMode(false)
        window?.isHidden = true
    }

    /// The friend's camera, as it comes to us.
    private func callFrom(friendsKey: Data, encryptedByLiveKit: Bool = true) async throws -> RemoteVideoTrack {
        friend = Room(roomOptions: Calls.options(Calls.keys(friendsKey, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        friend.setE2EEEnabled(encryptedByLiveKit)
        let camera = await LocalVideoTrack.createBufferTrack(
            source: .camera, options: BufferCaptureOptions(dimensions: .h720_169, fps: 15)
        )
        filming = film(try XCTUnwrap(camera.capturer as? BufferCapturer))
        try await friend.localParticipant.publish(videoTrack: camera)
        // LiveKit's server may never pass its largest size on to somebody who comes in the moment that starts.
        try await Task.sleep(for: .seconds(3))

        room = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        incoming = Incoming(room)
        try await room.connect(url: server, token: token("me"))
        look()
        var video: RemoteVideoTrack?
        try await waitFor("the friend's camera") {
            video = self.room.remoteParticipants.values.first?.trackPublications.values.first?.track as? RemoteVideoTrack
            return video != nil
        }
        return try XCTUnwrap(video)
    }

    /// As often as the app does.
    private func look() {
        looking = Task {
            while !Task.isCancelled {
                let care = incoming.look(undecryptable: [])
                said.append(care)
                try? await Task.sleep(for: .milliseconds(care.soon ? 500 : 1500))
            }
        }
    }

    /// The friend is there, and hears you hum.
    private func talk() async throws {
        let sound = try soundWithoutDevices()
        friend = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        try await friend.connect(url: server, token: token("friend"))
        room = Room(delegate: self, roomOptions: Calls.options(Calls.keys(Self.key, slot: 3)))
        incoming = Incoming(room)
        try await room.connect(url: server, token: token("me"))
        look()
        filming = hum(in: sound.mixer)
        try await incoming.setMicrophone(enabled: true, captureOptions: .noProcessing)
        try await waitFor("your voice") { self.come.packets > 0 }
    }

    /// The friend hums into what goes out with a shared screen. It's sent without spare copies: where there are some, what
    /// nothing decrypts is mostly silent.
    @discardableResult
    private func friendShares(_ options: RoomOptions? = nil) async throws -> LocalTrackPublication {
        if friend == nil {
            friend = Room(roomOptions: options ?? Calls.options(Calls.keys(Self.key, slot: 3)))
            try await friend.connect(url: server, token: token("friend"))
            filming = hum(in: AudioManager.shared.mixer)
        }
        let shared = await LocalAudioTrack.createTrack(options: .noProcessing)
        return try await friend.localParticipant.publish(audioTrack: shared, options: AudioPublishOptions(dtx: false, red: false))
    }

    private func theirSound(after old: RemoteAudioTrack? = nil) async throws -> RemoteAudioTrack {
        var sound: RemoteAudioTrack?
        try await waitFor("the friend's sound") {
            sound = self.room.remoteParticipants.values.first?.trackPublications.values.first?.track as? RemoteAudioTrack
            return sound != nil && sound !== old
        }
        return try XCTUnwrap(sound)
    }

    /// The friend's hum, within two seconds, and no noise.
    private func isHeard(_ sound: RemoteAudioTrack, _ how: String) async throws {
        let heard = Loudest()
        sound.add(audioRenderer: heard)
        defer { sound.remove(audioRenderer: heard) }
        try await Task.sleep(for: .seconds(2))
        XCTAssertGreaterThan(heard.level, 0.05, "it's heard, \(how)")
        XCTAssertLessThan(heard.level, 0.3, "and it isn't noise, \(how)")
    }

    /// This Mac has no microphone and no loudspeaker. The app waits for CallKit otherwise.
    @discardableResult
    private func soundWithoutDevices() throws -> AudioManager {
        try AudioManager.shared.setManualRenderingMode(true)
        try AudioManager.shared.setEngineAvailability(.default)
        return AudioManager.shared
    }

    /// The friend says so now and then: whoever has just come hasn't heard it.
    private func friendHasRoom(for kilobits: Int) {
        asking?.cancel()
        asking = Task {
            while !Task.isCancelled {
                try? await say(kilobits, in: friend)
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private func say(_ kilobits: Int, in room: Room) async throws {
        let word = Data("{\"voice\":\(kilobits)}".utf8)
        try await room.localParticipant.publish(data: word, options: DataPublishOptions(topic: "tether.voice", reliable: true))
    }

    /// Your own, as it goes out.
    private var sound: CallSound? { incoming.connection().sound }

    /// What has come of it at the friend's, without what's around the packets.
    private var come: (packets: Double, bytes: Double) {
        let voice = friend.remoteParticipants.values.first { $0.identity?.stringValue == "me" }?.trackPublications.values.first?.track
        let counted = voice?.statistics?.inboundRtpStream.first
        return (Double(counted?.packetsReceived ?? 0), Double(counted?.bytesReceived ?? 0))
    }

    /// How many bytes one of its packets has there just now.
    private func packet() async throws -> Double {
        // What was on its way is from before.
        try await Task.sleep(for: .seconds(2))
        let before = come
        try await waitFor("more of your voice") { self.come.packets > before.packets + 100 }
        let after = come
        return (after.bytes - before.bytes) / (after.packets - before.packets)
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
                let video = room.remoteParticipants.values.first?.trackPublications.values.first?.track?.statistics?.inboundRtpStream.first
                XCTFail("\(what) didn't come; \(video?.frameWidth ?? 0)x\(video?.frameHeight ?? 0), \(video?.framesDecoded ?? 0) pictures; \(notes)")
                throw CancellationError()
            }
            try await Task.sleep(for: .milliseconds(100))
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
        Task { @MainActor in
            guard room === self.room, !incoming.subscribed(publication, of: participant) else { return }
            refused.append(participant.identity?.stringValue ?? "")
        }
    }

    nonisolated func room(
        _ room: Room, participant: RemoteParticipant?, didReceiveData data: Data, forTopic topic: String, encryptionType: EncryptionType
    ) {
        guard let identity = participant?.identity?.stringValue else { return }
        let word = CallWord(topic: topic, payload: data)
        Task { @MainActor in
            words.append((identity, word, encryptionType))
            if room === self.room { incoming.heard(word, from: identity) }
        }
    }
}

/// The loudest that comes, as a share of the loudest there can be.
private final class Loudest: NSObject, AudioRenderer {
    private let loudest = OSAllocatedUnfairLock(initialState: 0.0)

    var level: Double { loudest.withLock { $0 } }

    func forget() { loudest.withLock { $0 = 0 } }

    func render(pcmBuffer: AVAudioPCMBuffer) {
        var loud = 0.0
        for at in stride(from: 0, to: Int(pcmBuffer.frameLength) * pcmBuffer.stride, by: pcmBuffer.stride) {
            if let whole = pcmBuffer.int16ChannelData?[0] { loud = max(loud, abs(Double(whole[at])) / 32_768) }
            if let parts = pcmBuffer.floatChannelData?[0] { loud = max(loud, abs(Double(parts[at]))) }
        }
        loudest.withLock { [loud] in $0 = max($0, loud) }
    }
}
