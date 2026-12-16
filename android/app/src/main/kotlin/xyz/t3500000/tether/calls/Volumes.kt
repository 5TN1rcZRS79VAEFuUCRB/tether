package xyz.t3500000.tether.calls

import io.livekit.android.room.Room
import io.livekit.android.room.track.RemoteAudioTrack
import io.livekit.android.room.track.Track
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/**
 * How loud each person's voice and each person's shared screen play, as
 * set on their call tiles. Kept by account, so all of someone's devices
 * follow it, for as long as the app runs. It isn't written anywhere: a list
 * of whom you turned up or down would say whom you talk to.
 */
object Volumes {
    /** As sent. */
    const val NORMAL = 1f
    /** Twice as loud, at most. */
    const val LOUDEST = 2f

    /** Hearing nobody in the call (until it's over). */
    val deafened = MutableStateFlow(false)

    /** (account, shared screen) to volume. */
    val levels = MutableStateFlow<Map<Pair<String, Boolean>, Float>>(emptyMap())

    /** Identities are "<user>:<device>". */
    private fun person(identity: String) = identity.substringBefore(':')

    fun get(levels: Map<Pair<String, Boolean>, Float>, identity: String, screen: Boolean) =
        levels[person(identity) to screen] ?: NORMAL

    fun set(room: Room, identity: String, screen: Boolean, level: Float) {
        levels.update { it + ((person(identity) to screen) to level.coerceIn(0f, LOUDEST)) }
        apply(room)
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
