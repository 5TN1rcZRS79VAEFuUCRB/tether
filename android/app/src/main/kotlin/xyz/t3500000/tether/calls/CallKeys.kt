package xyz.t3500000.tether.calls

import io.livekit.android.e2ee.BaseKeyProvider
import io.livekit.android.e2ee.E2EEManager
import io.livekit.android.e2ee.KeyProvider
import io.livekit.android.e2ee.KeyProviderKeySize
import io.livekit.android.room.Room
import livekit.org.webrtc.FrameCryptor
import livekit.org.webrtc.FrameCryptorKeyDerivationAlgorithm

/**
 * The call's media key, which every device in the conversation derives from
 * its MLS epoch. Set up exactly like the desktop's: the key is 32 raw bytes
 * in slot epoch mod 16, never ratcheted, and frames that don't decrypt are
 * dropped, never passed through.
 */
class CallKeys private constructor(private val base: BaseKeyProvider) : KeyProvider by base {
    @Volatile
    var index = 0
        private set

    constructor(key: ByteArray, index: Int) : this(
        BaseKeyProvider(
            "LKFrameEncryptionKey", // the salt for deriving frame keys
            "", // no marker for unencrypted frames: everything must decrypt
            0, // no ratcheting; keys change per epoch instead
            true, // one key for everyone
            -1, // never give up on someone: a few bad frames would end their media for good
            16, // key slots
            true, // drop frames while encryption isn't ready instead of passing them through
            FrameCryptorKeyDerivationAlgorithm.PBKDF2,
            KeyProviderKeySize.BITS_128,
        ),
    ) {
        set(key, index)
    }

    /** Put a key in its slot and encrypt with it from now on. */
    fun set(key: ByteArray, index: Int) {
        // The SDK's own setSharedKey only takes text; the bytes go straight in.
        base.rtcKeyProvider.setSharedKey(index, key)
        this.index = index
    }

    /** New senders start on the current slot. */
    override fun getLatestKeyIndex(participantId: String): Int = index

    /**
     * Move this device's existing senders to the current slot. The SDK only
     * reads the slot when a sender starts, and keeps its senders private.
     * Receivers read the slot from each frame, so they need nothing.
     */
    fun encryptWithCurrentKey(room: Room) {
        val manager = room.e2eeManager ?: return
        val me = room.localParticipant.identity ?: return
        val cryptors = runCatching {
            val field = E2EEManager::class.java.getDeclaredField("frameCryptors").apply { isAccessible = true }
            copyOf(field.get(manager) as Map<*, *>)
        }.getOrElse {
            android.util.Log.w("Tether", "Couldn't reach the call's encryptors", it)
            return
        }
        var senders = 0
        for ((key, cryptor) in cryptors) {
            if ((key as? Pair<*, *>)?.second == me && cryptor is FrameCryptor) {
                // One that has just ended refuses, and doesn't need it any more.
                runCatching { cryptor.keyIndex = index }.onSuccess { senders++ }
            }
        }
        android.util.Log.i("Tether", "encrypting $senders tracks with key slot $index")
    }
}

/** What's in LiveKit's [map] now. Its own threads put others' tracks in and take them out whenever they like. */
internal fun <K, V> copyOf(map: Map<K, V>): Map<K, V> {
    while (true) {
        try {
            return LinkedHashMap(map)
        } catch (_: ConcurrentModificationException) {
            // It changed on the way: once more.
        }
    }
}
