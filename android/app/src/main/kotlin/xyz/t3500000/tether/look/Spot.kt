package xyz.t3500000.tether.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.sqrt

/**
 * Where somebody is on a call's page just now, in dp, and what they look like
 * there. When they're shown in another way, on the line or among the pictures,
 * they go on from here.
 */
data class Spot(
    val place: Rect,
    /** How large their face is, in the middle of it. */
    val face: Float,
    /** How thick the ring round it is, if there's one. */
    val ring: Float,
    /** From 0, a picture with corners, to 1: round. */
    val round: Float,
    /** How round the corners are that it has, or would have. */
    val corner: Float,
)

/** Numbers on their way to what they should be, each as if a spring pulled it there. */
internal class Springs(count: Int) {
    private val at = FloatArray(count)
    private val speed = FloatArray(count)

    operator fun get(which: Int) = at[which]

    /** It's there, at once. */
    operator fun set(which: Int, goal: Float) {
        at[which] = goal
        speed[which] = 0f
    }

    /** It goes that fast now. */
    fun push(which: Int, speed: Float) {
        this.speed[which] = speed
    }

    /** `passed` seconds later. Whether it still moves. */
    fun step(which: Int, goal: Float, passed: Float, pull: Float = PULL, brake: Float = BRAKE): Boolean {
        val left = goal - at[which]
        if (abs(left) < 0.05f && abs(speed[which]) < 1f) {
            set(which, goal)
            return false
        }
        speed[which] += (left * pull - speed[which] * 2 * sqrt(pull) * brake) * passed
        at[which] += speed[which] * passed
        return true
    }

    companion object {
        /** How strongly the springs pull, and how much of a brake they have: with 1 they'd never go too far. */
        const val PULL = 190f
        const val BRAKE = 0.86f
    }
}

/** What only comes once everybody is nearly where they belong. */
internal class Later {
    private var since = WAITS + COMES

    /** How much of it there's to see, from 0 to 1. */
    var come by mutableFloatStateOf(1f)
        private set

    fun again() = go(0f)
    fun atOnce() = go(WAITS + COMES)

    /** `passed` seconds later. Whether there's more to come. */
    fun step(passed: Float): Boolean {
        if (since < WAITS + COMES) go(min(since + passed, WAITS + COMES))
        return since < WAITS + COMES
    }

    private fun go(since: Float) {
        this.since = since
        come = ((since - WAITS) / COMES).coerceIn(0f, 1f)
    }

    private companion object {
        /** Seconds until it comes, and how long that takes. */
        const val WAITS = 0.16f
        const val COMES = 0.26f
    }
}
