import Foundation
import os

/// Some of WebRTC's switches, set as on the other systems. LiveKit sets its
/// own just before it starts WebRTC, and has no way to add to them, so these
/// are added as they go by. If LiveKit has changed and they don't, everything
/// is as LiveKit has it. The same goes for a connection's settings.
enum WebRTC {
    /// Each packet of a voice carries the two before it as well (the default
    /// is one), so it takes three lost in a row to hear a gap. When the
    /// connection suddenly gets slow, video that nobody needs any more isn't
    /// sent, and less is asked of the encoder. And a voice that had to be held
    /// back for a while, so as not to break up, is in time again within
    /// seconds, not after a minute.
    ///
    /// To find out how much the connection takes, WebRTC sends a quick burst
    /// at the start. The voice's few small packets set it off and it came to
    /// nothing: the camera took 20 seconds to get to its full size. Now it
    /// waits for the camera's.
    private static let switches = "WebRTC-Audio-Red-For-Opus/Enabled-2/"
        + "WebRTC-Pacer-KeyframeFlushing/Enabled/WebRTC-CongestionWindow/QueueSize:350,MinBitrate:30000/"
        + "WebRTC-Audio-NetEqDelayManagerConfig/forget_factor:0.8/"
        + "WebRTC-Bwe-ProbingBehavior/min_packet_size:700/WebRTC-Bwe-ProbingConfiguration/min_probe_delta:10ms/"

    /// What WebRTC was last told, with LiveKit's own.
    private(set) nonisolated(unsafe) static var told = ""

    /// How often a connection was told not to wait for a path that's gone.
    private(set) nonisolated(unsafe) static var hurried = 0

    private static let lately = OSAllocatedUnfairLock(initialState: Hurry())

    /// The iPhone is in another network, or in one again.
    static func moved() {
        lately.withLock { $0.moved(at: ProcessInfo.processInfo.systemUptime) }
    }

    /// How many places in connections got their decryption before anything came through them.
    private(set) nonisolated(unsafe) static var ready = 0

    /// How many of one's own sounds and pictures got their encryption before anything of them went out.
    private(set) nonisolated(unsafe) static var sealed = 0

    /// Before anything of LiveKit's is used.
    static func addSwitches() { _ = (added, hurrying, noticing, decrypting, encrypting) }

    private static let added: Void = {
        let selector = NSSelectorFromString("configureFieldTrials:")
        guard let factory = NSClassFromString("LKRTCPeerConnectionFactory"),
              let method = class_getClassMethod(factory, selector)
        else { return }
        typealias Configure = @convention(c) (AnyObject, Selector, NSString?) -> Void
        let configure = unsafeBitCast(method_getImplementation(method), to: Configure.self)
        let add: @convention(block) (AnyObject, NSString?) -> Void = { factory, own in
            told = (own as String? ?? "") + switches
            configure(factory, selector, told as NSString)
        }
        method_setImplementation(method, imp_implementationWithBlock(add))
    }()

    /// When the iPhone got into another network, WebRTC went on sending over
    /// the one that was gone for three more seconds: nobody heard you for that
    /// long. LiveKit sets a connection's settings whenever it connects anew;
    /// for the five seconds after that, a path is given up as soon as a single
    /// ping stays without its answer for a quarter of a second. One must do:
    /// WebRTC only pings the path in use every 2.5 seconds here, and has no
    /// setting for that. Not all the time: over a full connection answers take
    /// long, too, and nothing is sent over a path that was given up. LiveKit
    /// connects anew then, so it's done once for each network.
    private static let hurrying: Void = {
        let selector = NSSelectorFromString("setConfiguration:")
        let (wait, tries) = ("iceUnwritableTimeout", "iceUnwritableMinChecks")
        guard let connection = NSClassFromString("LKRTCPeerConnection"),
              let method = class_getInstanceMethod(connection, selector),
              let settings = NSClassFromString("LKRTCConfiguration"),
              class_getProperty(connection, "connectionState") != nil,
              class_getProperty(settings, wait) != nil, class_getProperty(settings, tries) != nil
        else { return }
        typealias Set = @convention(c) (NSObject, Selector, NSObject) -> Bool
        let set = unsafeBitCast(method_getImplementation(method), to: Set.self)
        let hurry: @convention(block) (NSObject, NSObject) -> Bool = { connection, settings in
            // 0 and 1 are a call that only begins.
            guard let state = connection.value(forKey: "connectionState") as? Int, state > 1,
                  let turn = lately.withLock({ $0.starts(at: ProcessInfo.processInfo.systemUptime) })
            else { return set(connection, selector, settings) }
            settings.setValue(250, forKey: wait)
            settings.setValue(1, forKey: tries)
            let done = set(connection, selector, settings)
            settings.setValue(nil, forKey: wait)
            settings.setValue(nil, forKey: tries)
            guard done else { return set(connection, selector, settings) }
            hurried += 1
            DispatchQueue.global().asyncAfter(deadline: .now() + 5) { [weak connection] in
                if let connection, lately.withLock({ $0.turn == turn }) { _ = set(connection, selector, settings) }
            }
            return true
        }
        method_setImplementation(method, imp_implementationWithBlock(hurry))
    }()

    /// Whose sound LiveKit is asked to publish right now.
    @TaskLocal static var publishing: OwnSound?

    /// On a slow line a voice has to get smaller while it's being sent, but
    /// LiveKit gives nobody a way to its sender. So that's noticed as it's made,
    /// and the sound begins as big as it's to be just then: also when LiveKit
    /// publishes it once more by itself, after the connection was gone.
    private static let noticing: Void = {
        let selector = NSSelectorFromString("addTransceiverWithTrack:init:")
        guard let connection = NSClassFromString("LKRTCPeerConnection"),
              let method = class_getInstanceMethod(connection, selector),
              has("LKRTCMediaStreamTrack", "kind"), has("LKRTCRtpTransceiverInit", "sendEncodings"),
              has("LKRTCRtpTransceiver", "sender"), has("LKRTCRtpSender", "parameters", "setParameters:"),
              has("LKRTCRtpParameters", "encodings"), has("LKRTCRtpEncodingParameters", "setMaxBitrateBps:")
        else { return }
        typealias Add = @convention(c) (NSObject, Selector, NSObject, NSObject) -> NSObject?
        let add = unsafeBitCast(method_getImplementation(method), to: Add.self)
        let notice: @convention(block) (NSObject, NSObject, NSObject) -> NSObject? = { connection, track, settings in
            guard track.value(forKey: "kind") as? String == "audio", let own = OwnSound.of(track),
                  let encoding = (settings.value(forKey: "sendEncodings") as? [NSObject])?.first
            else { return add(connection, selector, track, settings) }
            let bits = own.size()
            encoding.setValue(bits, forKey: "maxBitrateBps")
            let place = add(connection, selector, track, settings)
            if let sender = place?.value(forKey: "sender") as? NSObject { own.goes(out: sender, with: bits) }
            return place
        }
        method_setImplementation(method, imp_implementationWithBlock(notice))
    }()

    private struct Keys {
        weak var it: NSObject?
        /// The one to encrypt with, by its place among them.
        var current: () -> Int32 = { 0 }
    }
    private static let keys = OSAllocatedUnfairLock(uncheckedState: Keys())
    private nonisolated(unsafe) static var empty = 0
    private nonisolated(unsafe) static var encryption = 0

    /// Whatever goes through the connections made from now on, either way, is encrypted with these: LiveKit's
    /// `BaseKeyProvider`.
    static func encrypt(with provider: NSObject, current: @escaping () -> Int32) {
        let name = "rtcKeyProvider"
        let own = provider.responds(to: NSSelectorFromString(name)) ? provider.value(forKey: name) as? NSObject : nil
        keys.withLockUnchecked { $0 = Keys(it: own, current: current) }
    }

    /// Makes an `LKRTCFrameCryptor`. An `init` takes what it's called on, and what it gives is to be kept.
    private typealias Make = @convention(c) (Unmanaged<NSObject>, Selector, NSObject, NSObject, NSString, UInt, NSObject) -> Unmanaged<NSObject>?

    /// The server sends somebody's sound as soon as there's a place for it in
    /// the connection, but LiveKit only decrypts it once it knows whose it is.
    /// What had come until then was played as it was: a burst of noise. So each
    /// place gets a decryption before the server's answer to it is taken in,
    /// and LiveKit's own takes over from that. Where somebody's sound has
    /// ended, somebody else's may be the next, so none is switched off any more
    /// either.
    private static let decrypting: Void = {
        let adds = NSSelectorFromString("addTransceiverOfType:init:")
        let answers = NSSelectorFromString("setRemoteDescription:completionHandler:")
        let makes = NSSelectorFromString("initWithFactory:rtpReceiver:participantId:algorithm:keyProvider:")
        let turns = NSSelectorFromString("setEnabled:")
        guard let connection = NSClassFromString("LKRTCPeerConnection"),
              let cryptor = NSClassFromString("LKRTCFrameCryptor") as? NSObject.Type,
              let adding = class_getInstanceMethod(connection, adds), let answering = class_getInstanceMethod(connection, answers),
              let making = class_getInstanceMethod(cryptor, makes), let turning = class_getInstanceMethod(cryptor, turns),
              has("LKRTCPeerConnection", "factory"), has("LKRTCRtpTransceiver", "mid", "receiver"), has("LKRTCRtpReceiver", "track"),
              has("LKRTCMediaStreamTrack", "kind", "setIsEnabled:")
        else { return }
        typealias Add = @convention(c) (NSObject, Selector, Int, NSObject) -> NSObject?
        typealias Answer = @convention(c) (NSObject, Selector, NSObject, AnyObject?) -> Void
        typealias Turn = @convention(c) (NSObject, Selector, Bool) -> Void
        let add = unsafeBitCast(method_getImplementation(adding), to: Add.self)
        let answer = unsafeBitCast(method_getImplementation(answering), to: Answer.self)
        let make = unsafeBitCast(method_getImplementation(making), to: Make.self)
        let turn = unsafeBitCast(method_getImplementation(turning), to: Turn.self)

        let note: @convention(block) (NSObject, Int, NSObject) -> NSObject? = { connection, kind, settings in
            let place = add(connection, adds, kind, settings)
            let places = objc_getAssociatedObject(connection, &empty) as? [NSObject] ?? []
            objc_setAssociatedObject(connection, &empty, places + [place].compactMap { $0 }, .OBJC_ASSOCIATION_RETAIN)
            return place
        }
        let decrypt: @convention(block) (NSObject, NSObject, AnyObject?) -> Void = { connection, description, done in
            var places = objc_getAssociatedObject(connection, &empty) as? [NSObject] ?? []
            // Those without a name aren't in the offer that this is the answer to.
            let offered = places.partition { $0.value(forKey: "mid") != nil }
            if let keys = keys.withLockUnchecked({ $0.it }), let factory = connection.value(forKey: "factory") as? NSObject {
                for case let receiver as NSObject in places[offered...].map({ $0.value(forKey: "receiver") }) {
                    // WebRTC calls the keys that everybody has "shared", and makes a copy of them for each other name.
                    let made = make(.passRetained(cryptor.init()), makes, factory, receiver, "shared", 0, keys)
                    // It stays with the receiver.
                    guard let made = made?.takeRetainedValue() else { continue }
                    turn(made, turns, true)
                    // Nobody has said yet how loud a sound is to be, or whether at all. LiveKit switches it on once it
                    // knows whose it is.
                    if let track = receiver.value(forKey: "track") as? NSObject, track.value(forKey: "kind") as? String == "audio" {
                        track.setValue(false, forKey: "isEnabled")
                    }
                    ready += 1
                }
            }
            objc_setAssociatedObject(connection, &empty, Array(places[..<offered]), .OBJC_ASSOCIATION_RETAIN)
            answer(connection, answers, description, done)
        }
        let stay: @convention(block) (NSObject, Bool) -> Void = { cryptor, on in
            if on { turn(cryptor, turns, on) }
        }
        method_setImplementation(adding, imp_implementationWithBlock(note))
        method_setImplementation(answering, imp_implementationWithBlock(decrypt))
        method_setImplementation(turning, imp_implementationWithBlock(stay))
    }()

    /// LiveKit only encrypts your own sound or picture once it's published. When the server's answer was there before
    /// that, the first of it went out as it was. So it gets its encryption together with its place in the connection,
    /// before the server hears of either. When LiveKit comes to make one, it's given that: WebRTC doesn't expect a
    /// second. If there can't be any, there's no place either: nothing goes out, and LiveKit says that it failed.
    private static let encrypting: Void = {
        let adds = NSSelectorFromString("addTransceiverWithTrack:init:")
        let makes = NSSelectorFromString("initWithFactory:rtpSender:participantId:algorithm:keyProvider:")
        guard let connection = NSClassFromString("LKRTCPeerConnection"),
              let cryptor = NSClassFromString("LKRTCFrameCryptor") as? NSObject.Type,
              let adding = class_getInstanceMethod(connection, adds), let making = class_getInstanceMethod(cryptor, makes),
              has("LKRTCPeerConnection", "factory"), has("LKRTCRtpTransceiver", "sender", "stopInternal"),
              has("LKRTCFrameCryptor", "setKeyIndex:", "setEnabled:")
        else { return }
        typealias Add = @convention(c) (NSObject, Selector, NSObject, NSObject) -> NSObject?
        let add = unsafeBitCast(method_getImplementation(adding), to: Add.self)
        let make = unsafeBitCast(method_getImplementation(making), to: Make.self)

        let encrypt: @convention(block) (NSObject, NSObject, NSObject) -> NSObject? = { connection, track, settings in
            let place = add(connection, adds, track, settings)
            let (keys, current) = WebRTC.keys.withLockUnchecked { ($0.it, $0.current) }
            guard let place, let keys else { return place }
            guard let factory = connection.value(forKey: "factory") as? NSObject, let sender = place.value(forKey: "sender") as? NSObject,
                  let made = make(.passRetained(cryptor.init()), makes, factory, sender, "shared", 0, keys)?.takeRetainedValue()
            else {
                _ = place.perform(NSSelectorFromString("stopInternal"))
                return nil
            }
            made.setValue(current(), forKey: "keyIndex")
            made.setValue(true, forKey: "enabled")
            objc_setAssociatedObject(sender, &encryption, made, .OBJC_ASSOCIATION_RETAIN)
            sealed += 1
            return place
        }
        let give: @convention(block) (Unmanaged<NSObject>, NSObject, NSObject, NSString, UInt, NSObject) -> Unmanaged<NSObject>? = {
            new, factory, sender, name, algorithm, keys in
            guard let made = objc_getAssociatedObject(sender, &encryption) as? NSObject else {
                return make(new, makes, factory, sender, name, algorithm, keys)
            }
            new.release()
            return .passRetained(made)
        }
        method_setImplementation(adding, imp_implementationWithBlock(encrypt))
        method_setImplementation(making, imp_implementationWithBlock(give))
    }()

    private static func has(_ name: String, _ selectors: String...) -> Bool {
        guard let type = NSClassFromString(name) else { return false }
        return selectors.allSatisfy { class_getInstanceMethod(type, NSSelectorFromString($0)) != nil }
    }
}

/// One's own sound in a call, as WebRTC sends it.
final class OwnSound: @unchecked Sendable {
    private struct State {
        /// What sends it. When it's published once more that's another one, and
        /// for a moment there may be two.
        let senders = NSHashTable<NSObject>.weakObjects()
        /// The bits a second that it was published with.
        var published: UInt32?
        /// When WebRTC was told the last time how big it's to be.
        var told = Date.distantPast
    }

    private nonisolated(unsafe) static var key = 0

    /// Whoever asks WebRTC for something has to wait for it.
    private let queue = DispatchQueue(label: "xyz.t3500000.tether.sound")
    private let state = OSAllocatedUnfairLock(uncheckedState: State())

    /// The bits a second to publish it with.
    fileprivate let size: @Sendable () -> UInt32

    init(size: @escaping @Sendable () -> UInt32) { self.size = size }

    /// Whose sound this is. LiveKit takes the same track when it publishes it
    /// once more.
    fileprivate static func of(_ track: NSObject) -> OwnSound? {
        if let own = WebRTC.publishing { objc_setAssociatedObject(track, &key, own, .OBJC_ASSOCIATION_RETAIN) }
        return objc_getAssociatedObject(track, &key) as? OwnSound
    }

    fileprivate func goes(out sender: NSObject, with bits: UInt32) {
        state.withLockUnchecked {
            $0.senders.add(sender)
            ($0.published, $0.told) = (bits, .now)
        }
    }

    /// The bits a second that it was published with last, if it can be given
    /// others.
    var published: UInt32? { state.withLockUnchecked { $0.published } }

    /// Whether WebRTC had been told its size already when it counted this, in
    /// microseconds since 1970.
    func wasTold(before time: Double) -> Bool { state.withLockUnchecked { $0.told.timeIntervalSince1970 < time / 1e6 } }

    /// It gets so many bits a second from now on.
    func resize(_ bits: UInt32) {
        state.withLockUnchecked { $0.told = .now }
        queue.async { [self] in
            for sender in state.withLockUnchecked({ $0.senders.allObjects }) {
                // This is a copy, and WebRTC only takes back the last one.
                guard let parameters = sender.value(forKey: "parameters") as? NSObject,
                      let encoding = (parameters.value(forKey: "encodings") as? [NSObject])?.first
                else { continue }
                encoding.setValue(bits, forKey: "maxBitrateBps")
                sender.setValue(parameters, forKey: "parameters")
            }
            state.withLockUnchecked { $0.told = .now }
        }
    }
}

/// When a call that connects anew gives up the path from before sooner.
struct Hurry {
    /// How often it has connected anew.
    private(set) var turn = 0
    private var elsewhere: Double?

    /// The iPhone is in another network, by its clock.
    mutating func moved(at now: Double) { elsewhere = now }

    /// It connects anew, for this time if it's to hurry: soon after that, and
    /// once.
    mutating func starts(at now: Double) -> Int? {
        defer { elsewhere = nil }
        turn += 1
        return elsewhere.flatMap { now - $0 < 10 ? turn : nil }
    }
}
