package xyz.t3500000.tether.look

import android.os.SystemClock
import android.view.ViewTreeObserver
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.LayoutDirection
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.round
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Something on its way to where it belongs, however fast it already goes:
 * quick at first and gentle at the end. A picture that comes late moves it by
 * no more than one that's nearly in time, so it may have to wait, but never jumps.
 */
internal class Glide(
    /** How far it is from there. */
    var away: Float,
    /** By how much that grows in a second. */
    var speed: Float = 0f,
) {
    /** So many seconds later. With [quick] at 20 it's nearly there after a third of a second. */
    fun step(quick: Float, passed: Float) {
        val time = min(passed, LATE)
        val pulled = speed + quick * away
        val left = exp(-quick * time)
        away = (away + pulled * time) * left
        speed = (speed - quick * pulled * time) * left
    }

    /** For each picture until it's there, once what set it in motion has been laid out: how far it still is. */
    suspend fun home(quick: Float, each: (Float) -> Unit) = eachPicture { passed ->
        step(quick, passed)
        if (abs(away) < 0.5f && abs(speed) < 15) {
            away = 0f
            speed = 0f
        }
        each(away)
        away != 0f || speed != 0f
    }

    companion object {
        const val LATE = 0.025f
    }
}

/** What's to be done for each picture, as long as it says so: so many seconds after the one before. */
internal suspend fun eachPicture(step: (Float) -> Boolean) {
    var before = withFrameNanos { it }
    while (withFrameNanos { now -> step((now - before) / 1e9f).also { before = now } }) Unit
}

/** What's new on the screen has been drawn, as pictures come in time again. When the last one did. */
internal suspend fun drawn(): Long {
    var last = withFrameNanos { it }
    repeat(6) {
        val now = withFrameNanos { it }
        if (now - last < Glide.LATE * 1e9f) return now
        last = now
    }
    return last
}

/**
 * Tether is to be seen, and was already before this moment. What changes until
 * then is there at once: its window comes in, or the screen goes on, and
 * that's enough of a movement.
 */
@Composable
internal fun inSight(): Boolean {
    val seen = remember { InSight() }
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    LifecycleStartEffect(view) {
        // When it comes back, its first picture would be one of how it was: that waits for what has changed, if not for long.
        var waits = seen.before
        val until = SystemClock.uptimeMillis() + 500
        val drawing = view.viewTreeObserver
        val first = ViewTreeObserver.OnPreDrawListener { !waits || SystemClock.uptimeMillis() > until }
        drawing.addOnPreDrawListener(first)
        val looks = scope.launch {
            withFrameNanos { waits = false }
            drawn()
            seen.now = true
        }
        onStopOrDispose {
            looks.cancel()
            if (drawing.isAlive) drawing.removeOnPreDrawListener(first)
            seen.now = false
            seen.before = true
        }
    }
    return seen.now
}

private class InSight(var now: Boolean = false, var before: Boolean = false)

/** A page, and how many are under it. */
internal data class Place(val page: String?, val depth: Int) {
    val key get() = "$depth $page"
}

/** The pages that are there, and the one that's on its way over another, or back from there. */
@Stable
internal class Turn(private var all: List<Place>) {
    /** The page that's to be seen, */
    var top by mutableStateOf(all.last())
        private set

    /** those that are drawn up, so also the ones under it, as they were left, and one that's leaving, */
    var there by mutableStateOf(listOf(all.last()))
        private set

    /** and the two that are seen while one moves over the other. */
    var upper by mutableStateOf<Place?>(null)
        private set
    var lower by mutableStateOf<Place?>(null)
        private set

    /** How much of the upper one is there, of 1. */
    var part by mutableFloatStateOf(1f)
        private set

    /** It's moving just now. Before that, there's a moment to draw what's new. */
    var moving by mutableStateOf(false)
        private set
    private var speed = 0f
    private var pulledAt = 0L

    /** These are the pages now. */
    fun go(now: List<Place>, still: Boolean) {
        if (now == all) return
        val was = top
        val next = now.last()
        all = now
        if (next != was) {
            top = next
            // The same two the other way round: it turns back from where it is.
            if (setOf(next, was) != setOf(upper, lower)) {
                val back = next.depth < was.depth
                begin(if (back) was else next, if (back) next else was, if (back) 1f else 0f)
            }
        }
        if (still) settle() else there = drawnUp()
    }

    private fun begin(over: Place, under: Place, at: Float) {
        upper = over
        lower = under
        part = at
        speed = 0f
    }

    private fun drawnUp() = (there.filter(all::contains) + listOfNotNull(lower, upper, top)).distinct()

    /** A finger pulls the upper one away, so far. What's under it shows as it was left. */
    fun pull(away: Float) {
        val under = all.getOrNull(all.size - 2) ?: return
        if (upper != top || lower != under) {
            begin(top, under, 1f)
            there = drawnUp()
        }
        // As fast as the finger was, it goes on when that lets go.
        val now = System.nanoTime()
        val passed = (now - pulledAt) / 1e9f
        speed = if (passed < 0.1f) ((1 - away - part) / max(passed, 0.004f)).coerceIn(-FASTEST, FASTEST) else 0f
        pulledAt = now
        part = 1 - away
    }

    /** Moves it to where it belongs now. */
    suspend fun run() {
        val over = upper ?: return
        val goal = if (top == over) 1f else 0f
        try {
            var last = if (part == 0f || part == 1f) drawn() else withFrameNanos { it }
            moving = true
            val glide = Glide(part - goal, speed)
            while (abs(glide.away) > NEAR) withFrameNanos { now ->
                glide.step(if (goal == 1f) COMES else GOES, (now - last) / 1e9f)
                last = now
                part = (goal + glide.away).coerceIn(0f, 1f)
                speed = glide.speed
            }
            settle()
        } finally {
            moving = false
        }
    }

    private fun settle() {
        upper = null
        lower = null
        part = 1f
        speed = 0f
        there = there.filter { it in all && it != top } + top
    }

    companion object {
        /** How quick it is on its way in, and out. */
        const val COMES = 20f
        const val GOES = 23f

        /** No finger is faster: so many of its widths in a second. */
        const val FASTEST = 8f

        /** Less than two pixels. */
        const val NEAR = 0.0015f

        /** How far the lower one gives way, and how dark it gets. */
        const val GIVES = 0.25f
        const val DARK = 0.28f
    }
}

/** How it is for one page just now. */
@Stable
internal class PageNow(private val turn: Turn, private val place: Place, private val around: PageNow?) {
    /** It's the one to be seen, or about to be. */
    val onTop: Boolean get() = turn.top == place && around?.onTop != false

    private val moving: Boolean get() = turn.moving || around?.moving == true

    /** Something new may show on it: not while it moves, nor under another. */
    val open: Boolean get() = onTop && !moving

    /** It's there, and nothing moves any more: there's time for everything else. */
    val rests: Boolean get() = open && turn.upper == null && around?.rests != false

    suspend fun rest() {
        snapshotFlow { rests }.first { it }
    }
}

/** The page something is on. None, where there's only one. */
internal val LocalPageNow = staticCompositionLocalOf<PageNow?> { null }

/** What this is now. But while pages move, or on one that's under another, it's what it was: nothing's drawn anew then. */
@Composable
internal fun <T> StateFlow<T>.whileOpen(): State<T> {
    val page = LocalPageNow.current
    val now = collectAsStateWithLifecycle()
    return remember(now, page) {
        var kept = now.value
        derivedStateOf {
            if (page == null || page.open) kept = now.value
            kept
        }
    }
}

/** The very same thing as before for as long as it's equal: what's handed that isn't drawn again. */
@Composable
internal fun <T> same(now: T): T {
    val kept = remember { mutableListOf(now) }
    if (kept[0] != now) kept[0] = now
    return kept[0]
}

/**
 * The page on top (null: none over the first one). One comes in from the side,
 * over what was there, and goes back there; swiping back from the edge of the
 * screen takes it along. What's under it stays as it was left.
 */
@Composable
internal fun Pages(pages: List<String>, onBack: () -> Unit, content: @Composable (String?) -> Unit) {
    val all = remember(pages) { listOf(Place(null, 0)) + pages.mapIndexed { at, page -> Place(page, at + 1) } }
    val turn = remember { Turn(all) }
    // Under a call there's nobody to see it.
    turn.go(all, Looks.still || LocalCovered.current)
    val around = LocalPageNow.current
    val focus = LocalFocusManager.current
    var pulled by remember { mutableStateOf(false) }
    PredictiveBackHandler(pages.isNotEmpty()) { events ->
        try {
            events.collect {
                if (Looks.still) return@collect
                pulled = true
                turn.pull(it.progress)
            }
            onBack()
        } finally {
            pulled = false
        }
    }
    LaunchedEffect(turn.top) { if (turn.upper != null) focus.clearFocus() }
    LaunchedEffect(turn.top, pulled) { if (!pulled) turn.run() }
    val places = rememberSaveableStateHolder()
    Layout(
        {
            for (place in turn.there) key(place.key) {
                val now = remember { PageNow(turn, place, around) }
                val origins = remember { Origins() }
                Box((if (place == turn.top) Modifier else passed).layoutId(place)) {
                    CompositionLocalProvider(LocalPageNow provides now, LocalOrigins provides origins) {
                        places.SaveableStateProvider(place.key) { content(place.page) }
                    }
                }
            }
            Box(Modifier.layoutId(Unit).background(Color.Black))
        },
        Modifier.fillMaxSize().clipToBounds(),
    ) { all, room ->
        val whole = Constraints.fixed(room.maxWidth, room.maxHeight)
        val way = if (layoutDirection == LayoutDirection.Rtl) -1 else 1
        val measured = all.map { it.layoutId as? Place to it.measure(whole) }
        layout(whole.maxWidth, whole.maxHeight) {
            val upper = turn.upper
            for ((place, page) in measured) when (place) {
                null -> if (upper != null) page.placeWithLayer(0, 0, 1f) {
                    alpha = Turn.DARK * turn.part
                    compositingStrategy = CompositingStrategy.ModulateAlpha
                }
                upper, turn.lower, turn.top -> page.placeWithLayer(0, 0, if (place == upper) 2f else 0f) {
                    val over = turn.upper
                    // In whole pixels, or its letters would be blurred on the way.
                    translationX = if (over == null) 0f
                        else way * round(size.width * if (place == over) 1 - turn.part else -Turn.GIVES * turn.part)
                    // Drawn once, and then only moved.
                    compositingStrategy = if (over == null) CompositingStrategy.Auto else CompositingStrategy.Offscreen
                }
            }
        }
    }
    val open = all.map { it.key }
    var were by remember { mutableStateOf(open) }
    LaunchedEffect(open) {
        (were - open.toSet()).forEach(places::removeState)
        were = open
    }
}

/** Leaving, or under another one: a finger doesn't reach it, nor does it get read out. */
internal val passed = Modifier.clearAndSetSemantics {}.pointerInput(Unit) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() } }
}
