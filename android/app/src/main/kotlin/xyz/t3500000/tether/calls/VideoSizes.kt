package xyz.t3500000.tether.calls

import java.util.Collections
import livekit.org.webrtc.RtpParameters

/**
 * Puts the [sizes] in which LiveKit is about to send a video in order. They
 * come from small to big, and LiveKit would only turn them over: this is
 * called in place of that (app/build.gradle.kts sees to it).
 *
 * WebRTC takes the first for the smallest, and sends it however little the
 * connection has left for it. With the camera's biggest there, a slow
 * connection got it blocky and with three pictures a second, instead of the
 * middle one, clear and smooth. The middle one there is right: with next to
 * nothing it still looks better than the smallest. And what's first is what
 * people see in the first second, until the server can change sizes.
 *
 * A shared [screen] comes in two sizes ([SharedScreen]).
 */
fun orderSizes(sizes: MutableList<RtpParameters.Encoding>, screen: Boolean) {
    val biggest = sizes.last()
    // The middle one, or the smaller of two.
    val first = sizes[(sizes.size - 1) / 2]
    if (screen && first !== biggest) {
        // With less than this it looks worse than the smaller one.
        biggest.minBitrateBps = first.maxBitrateBps
        // Then who can't take it all gets fewer pictures, but gets them.
        sizes.forEach { it.numTemporalLayers = 3 }
    }
    // LiveKit gives the biggest the whole video's priority. WebRTC wants that
    // with the first, and refuses the video if it's anywhere else.
    val (bitrate, network) = biggest.bitratePriority to biggest.networkPriority
    biggest.bitratePriority = first.bitratePriority
    biggest.networkPriority = first.networkPriority
    first.bitratePriority = bitrate
    first.networkPriority = network
    Collections.swap(sizes, 0, sizes.indexOf(first))
}
