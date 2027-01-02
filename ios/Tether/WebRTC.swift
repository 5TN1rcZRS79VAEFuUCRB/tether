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

    /// The one that was last made anew. LiveKit keeps it to itself.
    private(set) nonisolated(unsafe) static weak var latest: NSObject?

    private static let lately = OSAllocatedUnfairLock(initialState: Hurry())

    /// The iPhone is in another network, or in one again.
    static func moved() {
        lately.withLock { $0.moved(at: ProcessInfo.processInfo.systemUptime) }
    }

    /// Before anything of LiveKit's is used.
    static func addSwitches() { _ = (added, hurrying) }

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
    /// long. So for five seconds after the call has connected anew, a path is
    /// given up as soon as a single ping stays without its answer for a
    /// quarter of a second. One must do: WebRTC only pings the path in use
    /// every 2.5 seconds here, and has no setting for that. Not all the time:
    /// over a full connection answers take long, too, and nothing is sent over
    /// a path that was given up. LiveKit connects anew then, so it's done once
    /// for each network.
    ///
    /// LiveKit sets a connection's settings first, and then sends the server
    /// an offer. Until that has its answer, there's nowhere else to go. If the
    /// path was given up before, LiveKit connected anew once more and didn't
    /// wait for the answer: see `goOn`.
    private static let hurrying: Void = {
        let (sets, answers) = (NSSelectorFromString("setConfiguration:"), NSSelectorFromString("setRemoteDescription:completionHandler:"))
        let (wait, tries) = ("iceUnwritableTimeout", "iceUnwritableMinChecks")
        guard let connection = NSClassFromString("LKRTCPeerConnection"),
              let setting = class_getInstanceMethod(connection, sets), let answering = class_getInstanceMethod(connection, answers),
              let settings = NSClassFromString("LKRTCConfiguration"), let description = NSClassFromString("LKRTCSessionDescription"),
              has(connection, "connectionState", "signalingState", "remoteDescription", "delegate"),
              has(settings, wait, tries), has(description, "sdp")
        else { return }
        typealias Set = @convention(c) (NSObject, Selector, NSObject) -> Bool
        typealias Answer = @convention(c) (NSObject, Selector, NSObject, AnyObject?) -> Void
        let set = unsafeBitCast(method_getImplementation(setting), to: Set.self)
        let answer = unsafeBitCast(method_getImplementation(answering), to: Answer.self)

        let anew: @convention(block) (NSObject, NSObject) -> Bool = { connection, settings in
            // 0 and 1 are a call that only begins.
            if let state = connection.value(forKey: "connectionState") as? Int, state > 1 {
                latest = connection
                lately.withLock { $0.starts() }
                objc_setAssociatedObject(connection, &own, settings, .OBJC_ASSOCIATION_RETAIN)
                goOn(connection)
            }
            return set(connection, sets, settings)
        }
        let answered: @convention(block) (NSObject, NSObject, AnyObject?) -> Void = { connection, description, done in
            // LiveKit also sets the one from before again, to take back an offer.
            let before = (connection.value(forKey: "remoteDescription") as? NSObject)?.value(forKey: "sdp") as? String
            answer(connection, answers, description, done)
            guard let settings = objc_getAssociatedObject(connection, &own) as? NSObject, description.value(forKey: "sdp") as? String != before,
                  let turn = lately.withLock({ $0.answered(at: ProcessInfo.processInfo.systemUptime) })
            else { return }
            settings.setValue(250, forKey: wait)
            settings.setValue(1, forKey: tries)
            let hurries = set(connection, sets, settings)
            settings.setValue(nil, forKey: wait)
            settings.setValue(nil, forKey: tries)
            guard hurries else { return }
            hurried += 1
            DispatchQueue.global().asyncAfter(deadline: .now() + 5) { [weak connection] in
                if let connection, lately.withLock({ $0.turn == turn }) { _ = set(connection, sets, settings) }
            }
        }
        method_setImplementation(setting, imp_implementationWithBlock(anew))
        method_setImplementation(answering, imp_implementationWithBlock(answered))
    }()

    private static func has(_ type: AnyClass, _ properties: String...) -> Bool {
        properties.allSatisfy { class_getProperty(type, $0) != nil }
    }

    /// The settings LiveKit last gave a connection.
    private nonisolated(unsafe) static var own = 0

    /// When LiveKit connects anew, it first waits until the connection is
    /// there, and only then sends the server its offer. But if it has sent one
    /// already and the answer got lost, it takes another to bring the
    /// connection back: LiveKit waited for ten seconds, and then started the
    /// call from the beginning. So it hears that the connection is there.
    private static func goOn(_ connection: NSObject) {
        let waitsForAnswer = 1
        if connection.value(forKey: "signalingState") as? Int == waitsForAnswer { tell(connected, about: connection) }
    }

    static let connected = 2, disconnected = 3

    /// LiveKit hears that a connection is in that state now.
    static func tell(_ state: Int, about connection: NSObject) {
        let changed = NSSelectorFromString("peerConnection:didChangeConnectionState:")
        guard let listens = connection.value(forKey: "delegate") as? NSObject, listens.responds(to: changed) else { return }
        typealias Changed = @convention(c) (NSObject, Selector, NSObject, Int) -> Void
        unsafeBitCast(listens.method(for: changed), to: Changed.self)(listens, changed, connection, state)
    }
}

/// When a call that connects anew gives up the path from before sooner.
struct Hurry {
    /// How often it has connected anew.
    private(set) var turn = 0
    private var elsewhere: Double?
    private var connecting = false

    /// The iPhone is in another network, by its clock.
    mutating func moved(at now: Double) { elsewhere = now }

    /// It connects anew.
    mutating func starts() {
        turn += 1
        connecting = true
    }

    /// The server has answered, for this time if it's to hurry now: soon after
    /// that, and once.
    mutating func answered(at now: Double) -> Int? {
        guard connecting else { return nil }
        connecting = false
        defer { elsewhere = nil }
        return elsewhere.flatMap { now - $0 < 10 ? turn : nil }
    }
}
