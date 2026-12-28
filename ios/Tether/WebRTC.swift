import Foundation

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
    /// long. LiveKit sets a connection's settings whenever it connects anew;
    /// for the five seconds after that, a path is given up as soon as a single
    /// ping stays without its answer for a quarter of a second. One must do:
    /// WebRTC only pings the path in use every 2.5 seconds here, and has no
    /// setting for that. Not all the time: over a full connection answers take
    /// long, too, and nothing is sent over a path that was given up.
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
            guard let state = connection.value(forKey: "connectionState") as? Int, state > 1 else {
                return set(connection, selector, settings)
            }
            settings.setValue(250, forKey: wait)
            settings.setValue(1, forKey: tries)
            let done = set(connection, selector, settings)
            settings.setValue(nil, forKey: wait)
            settings.setValue(nil, forKey: tries)
            guard done else { return set(connection, selector, settings) }
            hurried += 1
            DispatchQueue.global().asyncAfter(deadline: .now() + 5) { [weak connection] in
                if let connection { _ = set(connection, selector, settings) }
            }
            return true
        }
        method_setImplementation(method, imp_implementationWithBlock(hurry))
    }()
}
