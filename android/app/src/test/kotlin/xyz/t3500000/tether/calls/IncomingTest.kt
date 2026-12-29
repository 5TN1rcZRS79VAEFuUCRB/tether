package xyz.t3500000.tether.calls

import android.net.NetworkCapabilities.TRANSPORT_BLUETOOTH
import android.net.NetworkCapabilities.TRANSPORT_CELLULAR
import android.net.NetworkCapabilities.TRANSPORT_ETHERNET
import android.net.NetworkCapabilities.TRANSPORT_VPN
import android.net.NetworkCapabilities.TRANSPORT_WIFI
import io.livekit.android.webrtc.copy
import java.math.BigInteger
import livekit.org.webrtc.PeerConnection.AdapterType
import livekit.org.webrtc.PeerConnection.RTCConfiguration
import livekit.org.webrtc.RTCStats
import livekit.org.webrtc.RTCStatsReport
import org.junit.Assert.assertEquals
import org.junit.Test
import xyz.t3500000.tether.core.CallSound

class IncomingTest {
    private fun kind(vararg transports: Int) = kindOfNetwork(transports::contains)

    @Test
    fun webRtcHearsWhichNetworkIsUsed() {
        assertEquals(AdapterType.WIFI, kind(TRANSPORT_WIFI))
        assertEquals(AdapterType.CELLULAR, kind(TRANSPORT_CELLULAR))
        assertEquals(AdapterType.ETHERNET, kind(TRANSPORT_ETHERNET))
        assertEquals(AdapterType.UNKNOWN, kind(TRANSPORT_BLUETOOTH))
        // It says what it goes over as well.
        assertEquals(AdapterType.VPN, kind(TRANSPORT_WIFI, TRANSPORT_VPN))
        assertEquals(AdapterType.VPN, kind(TRANSPORT_CELLULAR, TRANSPORT_VPN))
    }

    /** It copies the call's settings each time it connects anew. */
    @Test
    fun liveKitHandsItOn() {
        val settings = RTCConfiguration(emptyList())
        assertEquals(AdapterType.UNKNOWN, settings.copy().networkPreference)
        settings.networkPreference = AdapterType.CELLULAR
        assertEquals(AdapterType.CELLULAR, settings.copy().networkPreference)
    }

    private fun counted(type: String, id: String, vararg members: Pair<String, Any>) = RTCStats(5_000_250, type, id, mapOf(*members))

    private fun report(vararg counted: RTCStats) = RTCStatsReport(5_000_250, counted.associateBy { it.id })

    /** With the microphone and the camera on. Another sound was published before, and is gone. */
    private val goes = report(
        counted("transport", "way", "selectedCandidatePairId" to "Wi-Fi"),
        counted("candidate-pair", "mobile data", "nominated" to true, "availableOutgoingBitrate" to 9e6),
        counted("candidate-pair", "Wi-Fi", "nominated" to true, "availableOutgoingBitrate" to 450e3),
        counted("outbound-rtp", "gone", "kind" to "audio", "targetBitrate" to 64e3, "packetsSent" to 9_000L),
        counted("media-source", "pictures", "kind" to "video", "trackIdentifier" to "camera"),
        counted("media-source", "talk", "kind" to "audio", "trackIdentifier" to "microphone"),
        counted(
            "outbound-rtp", "voice", "kind" to "audio", "mediaSourceId" to "talk", "remoteId" to "voice there",
            "targetBitrate" to 20e3, "packetsSent" to 1_500L, "bytesSent" to BigInteger("180000"), "headerBytesSent" to BigInteger("36000"),
        ),
        counted("remote-inbound-rtp", "voice there", "kind" to "audio", "packetsLost" to 7),
        counted(
            "outbound-rtp", "small", "kind" to "video", "mediaSourceId" to "pictures", "remoteId" to "small there",
            "bytesSent" to BigInteger("50000"), "headerBytesSent" to BigInteger("1000"),
        ),
        counted("remote-inbound-rtp", "small there", "kind" to "video", "packetsLost" to 90),
        counted("outbound-rtp", "big", "kind" to "video", "mediaSourceId" to "pictures", "bytesSent" to BigInteger("700000"), "headerBytesSent" to BigInteger("9000")),
    )

    @Test
    fun yourOwnSoundIsCounted() {
        assertEquals(CallSound("TR_1", 32_000u, 20_000u, 1_500u, 7), goes.sound("microphone", "TR_1", 32_000))
        val nothingYet = CallSound("TR_2", 32_000u, 0u, 0u, 0)
        assertEquals(nothingYet, goes.sound("another", "TR_2", 32_000))
        // WebRTC's track is gone.
        assertEquals(nothingYet, goes.sound(null, "TR_2", 32_000))
        assertEquals(nothingYet, report().sound("microphone", "TR_2", 32_000))
    }

    @Test
    fun yourOwnVideosAreCountedInAllTheirSizes() {
        assertEquals(760_000uL, goes.videoBytesSent())
        assertEquals(0uL, report().videoBytesSent())
    }

    /** More than one may be nominated, as with mobile data beside the Wi-Fi. */
    @Test
    fun theWayInUseIsKnown() {
        assertEquals("Wi-Fi", goes.pair()?.id)
        assertEquals(null, report().pair())
        assertEquals(null, report(counted("transport", "way")).pair())
    }

    /** How late a voice is goes by how many of its packets have come until then. */
    @Test
    fun itsKnownWhenSomethingWasCounted() {
        val voice = counters(counted("inbound-rtp", "voice", "packetsReceived" to 250L), report = null)
        assertEquals(5_000.25, voice.countedAt, 0.0)
        assertEquals(250uL, voice.packetsReceived)
        assertEquals(0.0, counters(inbound = null, report = null).countedAt, 0.0)
    }
}
