package xyz.t3500000.tether.ui

import androidx.compose.animation.core.animate
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.center
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toSize
import kotlin.math.abs
import kotlin.math.max
import kotlinx.coroutines.launch

/** How far a picture is zoomed into, and how far it's been moved for that. */
@Stable
class Zoom {
    var scale by mutableFloatStateOf(1f)
        private set
    var offset by mutableStateOf(Offset.Zero)
        private set
    val zoomed get() = scale > 1f

    /** The picture's width over its height, if it doesn't fill the box: then it ends before that does. */
    var shape: Float? = null

    fun reset() {
        scale = 1f
        offset = Offset.Zero
    }

    /** That far, with what's at this point (from the middle) staying there, or moving along. Never past the picture's edges. */
    fun to(next: Float, at: Offset, size: IntSize, pan: Offset = Offset.Zero) {
        val goal = next.coerceIn(1f, MOST)
        val moved = at + pan - (at - offset) * (goal / scale)
        val whole = size.toSize()
        val picture = when (val shape = shape) {
            null -> whole
            else -> if (whole.width / shape <= whole.height) Size(whole.width, whole.width / shape) else Size(whole.height * shape, whole.height)
        }
        val across = max(0f, picture.width * goal - whole.width) / 2
        val down = max(0f, picture.height * goal - whole.height) / 2
        offset = Offset(moved.x.coerceIn(-across, across), moved.y.coerceIn(-down, down))
        scale = goal
    }

    companion object {
        private const val MOST = 8f

        /** With two taps. */
        const val USUAL = 2.5f
    }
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
            onDoubleTap = { place ->
                val at = place - size.center.toOffset()
                scope.launch {
                    animate(zoom.scale, if (zoom.zoomed) 1f else Zoom.USUAL) { now, _ -> zoom.to(now, at, size) }
                }
            },
        )
    }.pointerInput(zoom) {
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
