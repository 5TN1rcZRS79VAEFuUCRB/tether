package xyz.t3500000.tether.calls

import android.net.NetworkCapabilities.TRANSPORT_BLUETOOTH
import android.net.NetworkCapabilities.TRANSPORT_CELLULAR
import android.net.NetworkCapabilities.TRANSPORT_ETHERNET
import android.net.NetworkCapabilities.TRANSPORT_VPN
import android.net.NetworkCapabilities.TRANSPORT_WIFI
import io.livekit.android.webrtc.copy
import livekit.org.webrtc.PeerConnection.AdapterType
import livekit.org.webrtc.PeerConnection.RTCConfiguration
import org.junit.Assert.assertEquals
import org.junit.Test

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
}
