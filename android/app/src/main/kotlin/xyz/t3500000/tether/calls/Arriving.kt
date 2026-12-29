package xyz.t3500000.tether.calls

import io.livekit.android.room.Room
import java.util.Collections
import java.util.WeakHashMap
import livekit.org.webrtc.AudioTrack
import livekit.org.webrtc.FrameCryptor
import livekit.org.webrtc.FrameCryptorAlgorithm
import livekit.org.webrtc.FrameCryptorFactory
import livekit.org.webrtc.FrameCryptorKeyProvider
import livekit.org.webrtc.PeerConnectionFactory
import livekit.org.webrtc.RtpReceiver

/**
 * Decrypts others' sounds and pictures from their first packet on. What isn't
 * encrypted at all is never played.
 *
 * LiveKit does it once it knows whose a track is, and it can hear of that a
 * moment after the server has begun to send it. Until then WebRTC played what
 * came as it was: a shared screen's sound began with a burst of noise. So
 * LiveKit calls these (app/build.gradle.kts sees to it).
 */
object Arriving {
    private val decryptors = Collections.synchronizedMap(WeakHashMap<RtpReceiver, FrameCryptor>())

    /** Something new is about to come in through [receiver]. The server isn't told that it may send it before this is done. */
    @JvmStatic
    fun begins(room: Room, receiver: RtpReceiver) {
        val encryption = room.e2eeManager ?: return
        // Nobody has said yet how loud it's to be, or whether at all.
        // LiveKit switches it on when it knows whose it is.
        (receiver.track() as? AudioTrack)?.setEnabled(false)
        // They all have the same key.
        val made = FrameCryptorFactory.createFrameCryptorForRtpReceiver(
            encryption.peerConnectionFactory, receiver, "anybody", FrameCryptorAlgorithm.AES_GCM, encryption.keyProvider.rtcKeyProvider,
        )
        val decryptor = Decryptor(made.nativeFrameCryptor)
        // While it's off, it lets everything through.
        decryptor.isEnabled = true
        decryptors[receiver] = decryptor
    }

    /** For LiveKit, in place of a new one: that would be off for a moment, with packets coming in. */
    @JvmStatic
    fun decryptor(
        factory: PeerConnectionFactory, receiver: RtpReceiver, identity: String, algorithm: FrameCryptorAlgorithm, keys: FrameCryptorKeyProvider,
    ): FrameCryptor =
        decryptors.remove(receiver) ?: FrameCryptorFactory.createFrameCryptorForRtpReceiver(factory, receiver, identity, algorithm, keys)

    /** WebRTC only tells when something changes, so whoever listens later hears how it has gone so far. */
    private class Decryptor(native: Long) : FrameCryptor(native), FrameCryptor.Observer {
        private var state: FrameCryptionState? = null
        private var observer: Observer? = null

        init {
            super.setObserver(this)
        }

        @Synchronized
        override fun setObserver(observer: Observer?) {
            this.observer = observer
            state?.let { observer?.onFrameCryptionStateChanged("", it) }
        }

        @Synchronized
        override fun onFrameCryptionStateChanged(identity: String?, state: FrameCryptionState) {
            this.state = state
            observer?.onFrameCryptionStateChanged(identity, state)
        }
    }
}
