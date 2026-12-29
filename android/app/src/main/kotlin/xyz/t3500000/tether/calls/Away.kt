package xyz.t3500000.tether.calls

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import xyz.t3500000.tether.core.Absent
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.Ringing as Rings

/** Somebody of a group who isn't in its call. */
data class Away(val userId: String, val name: String, val state: Rings) {
    val rings get() = state == Rings.NOW

    /** What there is to say about them, if anything. */
    val news: String?
        get() = when (state) {
            Rings.NO -> null
            Rings.NOW -> "Ringing…"
            Rings.TURNED_DOWN -> "Declined"
            Rings.NO_ANSWER -> "No answer"
        }

    /** What a screen reader says of them. */
    val says: String
        get() = when (state) {
            Rings.NO -> "Ring $name"
            Rings.NOW -> "Ringing $name…"
            Rings.TURNED_DOWN -> "$name declined. Ring again"
            Rings.NO_ANSWER -> "No answer from $name. Ring again"
        }
}

/** Those of a group's [members] who aren't [there]. Whoever you've blocked isn't yours to ring. */
internal fun whoIsAway(members: List<Person>, there: Set<String>, state: (String) -> Rings): List<Away> =
    members.filter { !it.blocked && it.userId !in there }.map { Away(it.userId, it.username, state(it.userId)) }

/** Whoever of a group isn't in its call, and what comes of ringing them. */
class Others {
    private val absent = Absent()

    /** Rung from this phone. */
    private val wanted = mutableSetOf<String>()
    private var timer: Job? = null

    /** Keeps this up to date, for as long as this phone is in the call. */
    var following: Job? = null
    private val awayState = MutableStateFlow<List<Away>>(emptyList())
    private val changesState = MutableStateFlow(0)

    val away: StateFlow<List<Away>> = awayState

    /** Goes up whenever it has to be looked at again. */
    val changes: StateFlow<Int> = changesState

    /** How many places on the screen show them just now, with what comes of it. */
    var shown = 0

    /** Whether anybody is being rung. */
    val ring get() = absent.rings()

    /** `false`: they're being rung already. */
    fun ring(userId: String, fromHere: Boolean): Boolean {
        if (!absent.ring(userId)) return false
        if (fromHere) wanted += userId
        changed()
        return true
    }

    /** It couldn't be done. */
    fun stop(userId: String) {
        absent.stop(userId)
        changed()
    }

    /** They don't want to join now. Whether that has to be said, as nobody can see it. */
    fun turnedDown(userId: String): Boolean {
        absent.turnedDown(userId)
        changed()
        return absent.of(userId) == Rings.TURNED_DOWN && wanted.remove(userId) && shown == 0
    }

    fun changed() = changesState.update { it + 1 }

    /** [there] are in the call. Looks again by itself as soon as something is no longer so. */
    fun look(members: List<Person>, there: Set<String>, scope: CoroutineScope) {
        there.forEach(absent::stop)
        awayState.value = whoIsAway(members, there, absent::of)
        timer?.cancel()
        timer = absent.changesIn()?.let { seconds ->
            scope.launch {
                delay((seconds * 1000).toLong() + 20)
                changed()
            }
        }
    }

    /** This phone isn't in the call any more. */
    fun over() {
        following?.cancel()
        timer?.cancel()
    }
}
