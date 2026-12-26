import Foundation

/// Some of WebRTC's switches, set as on the other systems. LiveKit sets its
/// own just before it starts WebRTC, and has no way to add to them, so these
/// are added as they go by. If LiveKit has changed and they don't, everything
/// is as LiveKit has it.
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

    /// Before anything of LiveKit's is used.
    static func addSwitches() { _ = added }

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
}
