package xyz.t3500000.tether.ui

import androidx.compose.animation.core.animate
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.center
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toSize
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.launch

/** How far a picture is zoomed into, and how far it's been moved for that. */
@Stable
class Zoom {
    var scale by mutableFloatStateOf(1f)
        private set
    var offset by mutableStateOf(Offset.Zero)
        private set
    val zoomed get() = scale > 1f

    /** The picture's width over its height, if it doesn't just fill the box: it ends before that does, */
    var shape: Float? = null

    /** or goes on beyond it. */
    var covers = false

    fun reset() {
        scale = 1f
        offset = Offset.Zero
    }

    /** That far, with what's at this point (from the middle) staying there, or moving along. Never past the picture's edges. */
    fun to(next: Float, at: Offset, size: IntSize, pan: Offset = Offset.Zero) {
        val goal = next.coerceIn(1f, MOST)
        val moved = at + pan - (at - offset) * (goal / scale)
        val whole = size.toSize()
        val shape = shape
        val picture = when {
            shape == null -> Rect(Offset.Zero, whole)
            covers -> covering(shape, whole)
            whole.width / shape <= whole.height -> Rect(whole.center, 0f).inflate(whole.width / 2, whole.width / shape / 2)
            else -> Rect(whole.center, 0f).inflate(whole.height * shape / 2, whole.height / 2)
        }.translate(-whole.center)
        // What's beyond the box comes into sight little by little: at first there's nothing to look around in.
        val more = (goal - 1).coerceAtMost(1f)
        fun within(place: Float, first: Float, last: Float, half: Float): Float {
            val from = if (first < -half) -half + (first + half) * more else first
            val to = if (last > half) half + (last - half) * more else last
            return place.coerceIn(min(0f, half - to * goal), max(0f, -half - from * goal))
        }
        offset = Offset(
            within(moved.x, picture.left, picture.right, whole.width / 2), within(moved.y, picture.top, picture.bottom, whole.height / 2),
        )
        scale = goal
    }

    /** Where something is to be seen that lies in the middle there. All but the offset is in dp. */
    fun of(place: Rect, density: Float): Rect {
        val size = place.size * scale
        return Rect(place.center + offset / density - Offset(size.width, size.height) / 2f, size)
    }

    /** With two taps, or back again. */
    suspend fun twice(at: Offset, size: IntSize) = animate(scale, if (zoomed) 1f else USUAL) { now, _ -> to(now, at, size) }

    companion object {
        private const val MOST = 8f
        private const val USUAL = 2.5f
    }
}

private fun Rect.inflate(across: Float, down: Float) = Rect(left - across, top - down, right + across, bottom + down)

/**
 * Where a picture of this [shape] (its width over its height) lies when it's
 * as large as fills the box. Less is cut off at the top than at the bottom:
 * that's where faces are.
 */
internal fun covering(shape: Float, box: Size): Rect {
    val wide = max(box.width, box.height * shape)
    val high = max(wide / shape, box.height)
    return Rect(Offset((box.width - wide) / 2, (box.height - high) * 0.4f), Size(wide, high))
}

/**
 * Pinch or double-tap to zoom, drag to look around, and a tap for something
 * else. As long as it isn't zoomed, one finger's way over it is left to
 * what's around: to turn the page, or to pull it away. A picture with a
 * [shape] of its own lies in the middle, as large as it fits.
 */
@Composable
fun Modifier.zooms(zoom: Zoom, shape: Float?, onTap: () -> Unit): Modifier {
    zoom.shape = shape
    val scope = rememberCoroutineScope()
    val tapped by rememberUpdatedState(onTap)
    return clipToBounds().pointerInput(zoom) {
        detectTapGestures(
            onTap = { tapped() },
            onDoubleTap = { place -> scope.launch { zoom.twice(place - size.center.toOffset(), size) } },
        )
    }.pinches(zoom)
}

/**
 * Once it's shown in another way, as this one [goes], or there's somebody else
 * to see as well, it isn't zoomed any more, but goes on from where it was to be
 * seen: [lies] is told where that is, for where it lies.
 */
@Composable
internal fun Zoom.LetsGo(goes: Boolean, lies: ((Rect) -> Rect) -> Unit) {
    val density = LocalDensity.current.density
    val told by rememberUpdatedState(lies)
    DisposableEffect(this, goes) {
        onDispose { if (zoomed && !goes) told { of(it, density) } }
    }
}

/** Two fingers zoom, and one looks around in what's zoomed into. */
internal fun Modifier.pinches(zoom: Zoom, enabled: Boolean = true): Modifier {
    if (!enabled) return this
    // Also when the phone is turned it's never past the picture's edges.
    return onSizeChanged { zoom.to(zoom.scale, Offset.Zero, it) }.pointerInput(zoom) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            // A finger is never quite still: only past this does it move anything.
            var moved = Offset.Zero
            var pinched = 1f
            var moving = false
            do {
                val event = awaitPointerEvent()
                val pan = event.calculatePan()
                val wider = event.calculateZoom()
                moved += pan
                pinched *= wider
                val several = event.changes.count { it.pressed } > 1
                if (!moving && (several || zoom.zoomed)) {
                    moving = moved.getDistance() > viewConfiguration.touchSlop || abs(pinched - 1f) > 0.03f
                }
                if (moving) {
                    val between = event.calculateCentroid()
                    if (between != Offset.Unspecified) zoom.to(zoom.scale * wider, between - size.center.toOffset(), size, pan)
                }
                // Two fingers never turn the page or close it.
                if (moving || several) event.changes.forEach { if (it.positionChanged()) it.consume() }
            } while (event.changes.any { it.pressed })
        }
    }.graphicsLayer {
        scaleX = zoom.scale
        scaleY = zoom.scale
        translationX = zoom.offset.x
        translationY = zoom.offset.y
    }
}
