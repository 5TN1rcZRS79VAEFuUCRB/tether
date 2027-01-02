package xyz.t3500000.tether.calls

import com.twilio.audioswitch.AudioDevice
import io.livekit.android.room.Room
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.participant.Participant
import io.livekit.android.room.track.AudioTrack
import io.livekit.android.room.track.CameraPosition
import io.livekit.android.room.track.LocalTrackPublication
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.VideoTrack
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.sync.Mutex
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.look.Heard

/** One square in the call: a person, or the screen they're sharing. */
data class Tile(
    val key: String,
    val name: String,
    val local: Boolean,
    val screen: Boolean,
    val video: VideoTrack?,
    /** The camera or the screen is on, also in the moments in which its video is only about to come. */
    val on: Boolean,
    val muted: Boolean,
    /** Their media arrives but won't decrypt: a wrong or missing key. */
    val undecryptable: Boolean,
    /** A shared screen with its own sound (a phone mixes it into its voice). */
    val sound: Boolean = false,
    /** Like looking in a mirror: your own front camera. */
    val mirrored: Boolean = false,
    /** What's wrong with their connection to the call, if anything. */
    val trouble: String? = null,
    val speaking: Boolean = false,
) {
    /** Whose it is: which device of whom. */
    val identity get() = key.removeSuffix(SCREEN)
    val userId get() = key.substringBefore(':')

    /** What they're called, where it's about their screen. */
    val owner get() = if (screen) name.removeSuffix("'s screen") else name

    companion object {
        const val SCREEN = "/screen"
    }
}

/** A call this phone is in. */
class Call(
    val conversationId: String,
    val title: String,
    val dm: Boolean,
    val video: Boolean,
    /** It rang here until it was answered. */
    val rang: Ringing? = null,
) {
    @Volatile
    var callId: String? = null
    var room: Room? = null
    var keys: CallKeys? = null
    /** Looks after what comes in from [room]. */
    var incoming: Incoming? = null
    /** Joined someone else's call, rather than started one. */
    var joined = false
    /** Who's in that one already, as far as it's known before this phone is. */
    var company = emptyList<Person>()
    /** This phone is the one that started it, not finding one going on. */
    var started = false
    /** Those of the group who aren't in it. Null in one between two. */
    val others by lazy { if (dm) null else Others() }
    /** In [room], and not only on the way there. */
    var inside = false
    /** Been in a room. */
    var connected = false
    var someoneCame = false
    var over = false
    /** The other side ended it: when they're gone from the room, that's it. */
    var ended = false
    /** LiveKit is getting the connection back, */
    var reconnecting = false
    /** until it has had enough time for that. */
    var patience: Job? = null
    /** Nothing comes from the server just now. */
    var quiet = false
    /** The connection was lost for good, and this phone is joining again. */
    var rejoining = false
    /**
     * What this phone has sent to [room] from its microphone, its camera and its screen. While LiveKit connects anew it has
     * put them aside, to publish them again afterwards, and says that there are none.
     */
    val sent = mutableMapOf<Track.Source, LocalTrackPublication>()
    /** One change of that after the other. */
    val sending = Mutex()
    /** The camera is being turned. */
    var turning: Job? = null
    /** Counts who comes and goes, so a wait for someone to come back knows it's out of date. */
    var comings = 0
    /** Nobody else is here. While reconnecting the room itself is empty, so go by what's on screen. */
    val alone: Boolean
        get() {
            val room = room
            return if (room == null || reconnecting || rejoining) tiles.value.none { !it.local } else room.remoteParticipants.isEmpty()
        }

    val tiles = MutableStateFlow<List<Tile>>(emptyList())
    val status = MutableStateFlow<String?>("Connecting…")
    /** Since when someone else has been there, by the phone's own clock (elapsedRealtime). */
    val since = MutableStateFlow<Long?>(null)
    /** Someone's picture has the whole display. */
    var fullScreen = false
    /** Tucked away behind the chat ("Back to Chat"), still going. */
    val hidden = MutableStateFlow(false)
    /** Whose picture or screen has the whole display, by their tile. */
    val full = MutableStateFlow<String?>(null)
    val microphone = MutableStateFlow(true)
    /** It's on, or it will be as soon as you're in the call. */
    val camera = MutableStateFlow(false)
    /** The speaker rather than the earpiece, where there's no headset. */
    val speaker = MutableStateFlow(video)
    /** What the sound can come out of, */
    val outputs = MutableStateFlow<List<AudioDevice>>(emptyList())
    /** what it does come out of, */
    val output = MutableStateFlow<AudioDevice?>(null)
    /** and what kind of them was chosen by hand, though there's a headset, or of two. */
    var chosen: Class<out AudioDevice>? = null
    /** Android lets no sound of the microphone through: another app has it, or it's switched off for all of them. */
    val silenced = MutableStateFlow(false)
    /** Filming with the front camera rather than the back one. */
    val frontCamera = MutableStateFlow(true)
    val position get() = if (frontCamera.value) CameraPosition.FRONT else CameraPosition.BACK
    /** This phone's screen is going out to the call. */
    val sharing = MutableStateFlow(false)
    var screen: SharedScreen? = null
    /** The sound of the phone's apps, while sharing. */
    var screenSound: AutoCloseable? = null
    /** Sets how loud this phone's voice goes out. */
    var volume: AutomaticVolume? = null
    /** This phone's connection can't take any video just now. */
    val tooSlow = MutableStateFlow(false)

    /** Whether your microphone, camera or screen should go out. The microphone carries a shared screen's sound too. */
    fun wants(source: Track.Source): Boolean = when (source) {
        Track.Source.MICROPHONE -> microphone.value || screenSound != null
        Track.Source.CAMERA -> camera.value
        Track.Source.SCREEN_SHARE -> sharing.value
        else -> false
    }
    /** Identities whose media won't decrypt. */
    val undecryptable = mutableSetOf<String>()

    /**
     * Between two: what they sent is gone, and in a moment they are as well. Most often they've hung up, word of it is on its
     * way, and then the page goes down as it was while they were there.
     */
    val parting: Boolean
        get() {
            val room = room?.takeIf { dm && !reconnecting && !rejoining } ?: return false
            val them = voices.keys - room.localParticipant.identity?.value.orEmpty()
            return them.isNotEmpty() && room.remoteParticipants.values.none { it.sends(Track.Source.MICROPHONE) != null }
        }
    /** Goes on without them if it doesn't come. */
    var goodbye: Job? = null

    /** Rebuild the tiles from the room as it is now. Not while they're [parting], unless it's [sure]. */
    fun refresh(sure: Boolean = false) {
        if (parting && !sure) return
        if (reconnecting || rejoining) {
            if (rejoining) voices = emptyMap()
            // Everyone stays on screen until it's known who is still there,
            // but their videos are gone with the old connection.
            this.tiles.value = this.tiles.value.filter { !it.screen }.map { tile ->
                val stays = tile.local && !rejoining && camera.value
                tile.copy(video = tile.video.takeIf { stays }, muted = if (tile.local) !microphone.value else tile.muted)
            }
            return
        }
        val room = room ?: return
        val tiles = mutableListOf<Tile>()
        fun add(participant: Participant, local: Boolean) {
            val identity = participant.identity?.value ?: return
            val name = if (local) "You" else participant.name?.takeIf { it.isNotBlank() } ?: identity
            val microphone = participant.sends(Track.Source.MICROPHONE)
            val camera = participant.sends(Track.Source.CAMERA)
            val screen = participant.sends(Track.Source.SCREEN_SHARE)
            val broken = identity in undecryptable
            tiles += Tile(
                key = identity,
                name = name,
                local = local,
                screen = false,
                video = (camera?.track as? VideoTrack)?.takeIf { camera.muted.not() },
                on = camera?.muted == false,
                // Your own is also on while you're muted, for a shared screen's sound.
                muted = if (local) !this.microphone.value else microphone == null || microphone.muted,
                undecryptable = broken,
                mirrored = local && frontCamera.value,
                trouble = when (participant.connectionQuality) {
                    ConnectionQuality.POOR -> "Weak connection"
                    ConnectionQuality.LOST -> "Connection lost"
                    else -> null
                },
                speaking = participant.isSpeaking,
            )
            val screenSound = participant.sends(Track.Source.SCREEN_SHARE_AUDIO)?.track != null
            if (screen != null) {
                val label = if (local) "Your screen" else "$name's screen"
                tiles += Tile(
                    identity + Tile.SCREEN, label, local, screen = true, screen.track as? VideoTrack, on = true, muted = false, broken,
                    sound = screenSound,
                )
            }
        }
        inTheirOrder(room.remoteParticipants.values.sortedBy { it.joinedAt ?: Long.MAX_VALUE }, came) { it.identity?.value }
            .forEach { add(it, local = false) }
        add(room.localParticipant, local = true)
        this.tiles.value = tiles
        listen(room)
    }

    /** Everybody who has been in the call, in the order they came. */
    private val came = mutableListOf<String>()

    /** Whoever can be heard, and what listens to them. */
    private var voices = emptyMap<String, Pair<AudioTrack, Listening>>()

    /** To everybody who's there now, and to you, as the microphone hears you. */
    private fun listen(room: Room) {
        val before = voices
        voices = buildMap {
            for (participant in room.remoteParticipants.values + room.localParticipant) {
                val identity = participant.identity?.value ?: continue
                val track = participant.sends(Track.Source.MICROPHONE)?.track as? AudioTrack ?: continue
                val known = before[identity]?.takeIf { (theirs) -> theirs === track }
                put(identity, known ?: (track to Listening().also(track::addSink)))
            }
        }
    }

    /** How loud somebody is just now, from 0 to 1. If there's no sound to go by, what the server says. */
    fun loudness(tile: Tile): Float {
        if (if (tile.local) !microphone.value else tile.muted) return 0f
        voices[tile.identity]?.let { (_, listening) -> listening.loudness }?.let { return it }
        val participant = room?.getParticipantByIdentity(Participant.Identity(tile.identity)) ?: return 0f
        return Heard.said(participant.audioLevel)
    }
}

/** Who of a group's [members] is in its call already: those who are [known] to be, and whoever [rang] from there. */
internal fun whoIsThere(members: List<Person>, known: List<Person>, rang: String?): List<Person> {
    // You may be in it as well, with another device.
    val there = known.filter { one -> members.any { it.userId == one.userId } }
    return if (there.any { it.userId == rang }) there else members.filter { it.userId == rang } + there
}

/** What goes out from this phone. */
internal val SOURCES = listOf(Track.Source.MICROPHONE, Track.Source.CAMERA, Track.Source.SCREEN_SHARE)

/** What has to happen so that a microphone, a camera or a screen goes out, or doesn't any more. */
internal enum class Sending { NOTHING, SWITCH, TELL_ASIDE }

/**
 * It should be [on]. Does it go [out]? LiveKit doesn't know of any if that's null. Was what it sent before still on when it
 * put that [aside], if it did? And is it [possible] to send something new, or is it only just connecting?
 */
internal fun toSend(on: Boolean, out: Boolean?, aside: Boolean?, possible: Boolean): Sending = when {
    out != null -> if (out == on) Sending.NOTHING else Sending.SWITCH
    // It publishes that again afterwards, if it's on by then.
    aside != null && (!on || !possible) -> if (aside == on) Sending.NOTHING else Sending.TELL_ASIDE
    // It isn't there yet, and will be asked for later; or it's about to be there again.
    !on || !possible || aside == true -> Sending.NOTHING
    else -> Sending.SWITCH
}

/**
 * Whoever is there [now], in the order in which they [came]. Whoever was here
 * before keeps their place, also when they or this phone had to join again.
 */
internal fun <T> inTheirOrder(now: List<T>, came: MutableList<String>, identity: (T) -> String?): List<T> {
    for (someone in now) identity(someone)?.let { if (it !in came) came += it }
    return now.sortedBy { came.indexOf(identity(it)) }
}
