package xyz.t3500000.tether.look

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Where something is on its way from 0 to 1, as it's drawn. It's never somewhere else altogether from one picture to the
 * next: then it goes there quickly. A finger that has hold of it takes it along, once it has come to that.
 */
@Stable
internal class Along(private val scope: CoroutineScope) {
    private var last = Float.NaN
    private val glide = Glide(0f)
    private var away by mutableFloatStateOf(0f)
    private var going: Job? = null

    /** A finger has hold of it, and it has only just come there. */
    private var held = false
    private var comes = false

    /** A finger takes hold of it, or lets go of it. */
    fun hold(on: Boolean) {
        held = on
        if (on) comes = true
    }

    /** It's nowhere for now, and then at once where it belongs. */
    fun rest() {
        last = Float.NaN
        glide.away = 0f
        glide.speed = 0f
    }

    /** While it's drawn: where, if it belongs [at] there. */
    fun place(at: Float): Float {
        val jump = if (last.isNaN() || Looks.jumps) 0f else last - at
        last = at
        if (if (comes) jump != 0f else !held && abs(jump) > FAR) {
            comes = false
            glide.away += jump
            go()
        }
        // Asked for, so that it's drawn again when it's another.
        away
        return (at + glide.away).coerceIn(0f, 1f)
    }

    private fun go() {
        away = glide.away
        if (going?.isActive == true) return
        going = scope.launch {
            eachPicture { passed ->
                // A thousandth of its way is less than can be seen.
                glide.step(QUICK, passed)
                if (abs(glide.away) < 0.001f) glide.away = 0f.also { glide.speed = 0f }
                away = glide.away
                away != 0f
            }
        }
    }

    private companion object {
        /** No voice message is so short that it gets that far from one picture to the next. */
        const val FAR = 0.05f
    }
}

/**
 * Where something is that plays, in milliseconds, for each picture there is of it. The player says that in steps, and
 * asking it takes its time. So it's only asked now and then, and goes on evenly in between.
 */
internal class Playhead {
    /** Where it's shown to be. */
    private var at = 0f
    private var last = 0L

    /** Where the player said it is, when that was, and whether it had moved by then. */
    private var said = 0
    private var asked = 0L
    private var moves = false

    /** It's been moved there. */
    fun goesTo(place: Int) {
        at = place.toFloat()
        said = place
        moves = false
    }

    /** For the picture of [now], in nanoseconds, if it plays at that [speed]. [ask] is where the player says it is. */
    fun next(now: Long, speed: Float, ask: () -> Int): Float {
        val passed = (now - last) / 1e6f
        last = now
        if (now - asked >= EVERY * 1_000_000) {
            val place = ask()
            moves = place > said && now - asked < 3 * EVERY * 1_000_000
            said = place
            asked = now
        }
        val there = if (moves) said + (now - asked) / 1e6f * speed else said.toFloat()
        val behind = there - at
        // After a while without pictures it's just there, and else it gets a little faster or slower, but never goes back.
        at = if (abs(behind) > FAR || passed > EVERY) there
        else at + passed * speed * ((if (moves) 1 else 0) + behind / CATCHES_UP).coerceIn(0f, 2f)
        return at
    }

    private companion object {
        /** All in milliseconds. */
        const val EVERY = 100L
        const val FAR = 1000f
        const val CATCHES_UP = 300f
    }
}
