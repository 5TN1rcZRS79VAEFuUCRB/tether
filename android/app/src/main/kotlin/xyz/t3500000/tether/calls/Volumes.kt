package xyz.t3500000.tether.calls

import io.livekit.android.room.Room
import io.livekit.android.room.track.RemoteAudioTrack
import io.livekit.android.room.track.Track
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/**
 * How loud each person's voice and each person's shared screen play, as
 * set on their call tiles. Kept by account, so all of someone's devices
 * follow it, and remembered for the next calls.
 */
object Volumes {
    /** As sent. */
    const val NORMAL = 1f
    /** Twice as loud, at most. */
    const val LOUDEST = 2f

    /** Hearing nobody in the call (until it's over). */
    val deafened = MutableStateFlow(false)

    /** What's been set since the app started, or was in earlier calls, by whose it is. */
    val levels = MutableStateFlow<Map<String, Float>>(emptyMap())

    /** Somebody's voice, or the sound of the screen they share. Identities are "<user>:<device>". */
    fun whose(identity: String, screen: Boolean) = identity.substringBefore(':') + if (screen) "/screen" else ""

    fun get(levels: Map<String, Float>, identity: String, screen: Boolean) = levels[whose(identity, screen)] ?: NORMAL

    fun set(identity: String, screen: Boolean, level: Float) =
        levels.update { it + (whose(identity, screen) to level.coerceIn(0f, LOUDEST)) }

    /** As in earlier calls. Whatever was set since the app started stays: not all of it is remembered. */
    fun recall(earlier: Map<String, Double>) = levels.update { set -> earlier.mapValues { it.value.toFloat() } + set }

    /**
     * What can be turned up or down together: [first], then what else is theirs, as somebody has a voice and a screen they share.
     * And where nobody else is to be seen, [everybody] after that.
     */
    fun together(tiles: List<Tile>, first: Tile, everybody: Boolean = false): List<Tile> {
        val (theirs, others) = tiles.filter { !it.local && (!it.screen || it.sound) }.partition { it.identity == first.identity }
        return theirs.sortedByDescending { it.key == first.key } + if (everybody) others else emptyList()
    }

    /** Play everything in the room at the volumes set. */
    fun apply(room: Room) {
        val levels = levels.value
        val deafened = deafened.value
        for (participant in room.remoteParticipants.values) {
            val identity = participant.identity?.value ?: continue
            for ((source, screen) in listOf(Track.Source.MICROPHONE to false, Track.Source.SCREEN_SHARE_AUDIO to true)) {
                val track = participant.getTrackPublication(source)?.track as? RemoteAudioTrack ?: continue
                track.setVolume(if (deafened) 0.0 else get(levels, identity, screen).toDouble())
            }
        }
    }
}
