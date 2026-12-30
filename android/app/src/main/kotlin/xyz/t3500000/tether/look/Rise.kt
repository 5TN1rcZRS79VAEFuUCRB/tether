package xyz.t3500000.tether.look

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import kotlin.math.abs
import kotlin.math.round

/** What covers everything for a while, like a call. It comes up from below, and goes down there again. */
@Stable
internal class Rise<T : Any>(first: T?) {
    /** What's on it, also while it's on its way down. */
    var page by mutableStateOf(first)
        private set

    /** It should be there. */
    var up by mutableStateOf(first != null)
        private set

    /** It's there, and nothing's to be seen of what is under it. */
    var covers by mutableStateOf(first != null)
        private set

    /** How much of it is there, of 1. */
    var part by mutableFloatStateOf(if (first == null) 0f else 1f)
        private set
    private var speed = 0f

    /** This belongs there now, or nothing any more. */
    fun go(now: T?, still: Boolean) {
        if (now != null) page = now
        up = now != null
        if (!up) covers = false
        if (still) settle()
    }

    /** Moves it to where it belongs now. */
    suspend fun run() {
        val goal = if (up) 1f else 0f
        if (part != goal) {
            var last = if (part == 0f || part == 1f) drawn() else withFrameNanos { it }
            val glide = Glide(part - goal, speed)
            while (abs(glide.away) > Turn.NEAR) withFrameNanos { now ->
                glide.step(if (up) Turn.COMES else Turn.GOES, (now - last) / 1e9f)
                last = now
                part = (goal + glide.away).coerceIn(0f, 1f)
                speed = glide.speed
            }
        }
        settle()
    }

    private fun settle() {
        part = if (up) 1f else 0f
        speed = 0f
        covers = up
        if (!up) page = null
    }
}

/** What's on it, where it is just now. */
@Composable
internal fun <T : Any> Rising(rise: Rise<T>, content: @Composable (T) -> Unit) {
    LaunchedEffect(rise.up) { rise.run() }
    val page = rise.page ?: return
    Box(
        Modifier.fillMaxSize().then(if (rise.up) Modifier else passed)
            // In whole pixels, or its letters would be blurred on the way.
            .graphicsLayer { translationY = round(size.height * (1 - rise.part)) },
    ) { content(page) }
}
