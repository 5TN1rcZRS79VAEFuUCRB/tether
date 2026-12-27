package xyz.t3500000.tether.look

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

private const val THICK = 2.2f
private val voiceLine = Stroke(THICK, cap = StrokeCap.Round, join = StrokeJoin.Round)

/**
 * A voice message: the line, swinging for as long as somebody talks. How far
 * it has played, from 0 to 1, a finger can change.
 */
@Composable
fun Wave(
    at: Float,
    hue: Hue,
    modifier: Modifier = Modifier,
    /** The finger is there now, */
    onMove: (Float) -> Unit,
    /** and where it was let go of. */
    onEnd: (Float) -> Unit,
) {
    val now by rememberUpdatedState(at)
    val move by rememberUpdatedState(onMove)
    val end by rememberUpdatedState(onEnd)
    val turned = LocalLayoutDirection.current == LayoutDirection.Rtl
    fun PointerInputScope.part(x: Float) = (x / size.width).coerceIn(0f, 1f).let { if (turned) 1 - it else it }
    Box(
        modifier.height(26.dp)
            .pointerInput(turned) { detectTapGestures { end(part(it.x)) } }
            .pointerInput(turned) {
                var last = 0f
                detectHorizontalDragGestures({ last = part(it.x) }, { end(last) }, { end(last) }) { change, _ ->
                    last = part(change.position.x)
                    move(last)
                }
            }
            .drawWithCache {
                val wide = size.width / density - THICK
                val high = size.height / density
                val line = swinging(wide)
                onDrawBehind {
                    val gone = wide * now.coerceIn(0f, 1f)
                    alongside {
                        translate(THICK / 2, high / 2) {
                            clipRect(-THICK, -high, gone, high) { drawPath(line, hue.line, style = voiceLine) }
                            clipRect(gone, -high, wide + THICK, high) { drawPath(line, hue.line, 0.42f, voiceLine) }
                        }
                    }
                }
            },
    )
}

/**
 * For whoever has the screen read out: how far something has played, from 0 to 1, and a way to move it. While it plays
 * that would be read out again and again, over what's to be heard. So then it only says from where it plays.
 */
@Composable
fun Modifier.saysWhere(at: Float, playing: Boolean, words: (Float) -> String, onEnd: (Float) -> Unit): Modifier {
    val now by rememberUpdatedState(at)
    val end by rememberUpdatedState(onEnd)
    var from by remember(playing) { mutableFloatStateOf(at) }
    val said = if (playing) from else at
    return saysSlider("Where it's at", if (playing) "Playing from ${words(said)}" else words(said), said, 0f..1f) { to ->
        from = stepped(to, said, now)
        end(from)
    }
}

/** A step further or back is one from where it is now, not from where it was `said` to be. Android's are a twentieth. */
internal fun stepped(to: Float, said: Float, now: Float): Float =
    (if (abs(abs(to - said) - 0.05f) < 0.0001f) now + to - said else to).coerceIn(0f, 1f)

/** From (0, 0) to the right, straight at both ends. */
private fun swinging(wide: Float) = Path().apply {
    val swing = 5f
    val long = 13f
    val calm = min(long, wide / 3)
    val steps = max(ceil(wide / 1.5f).toInt(), 1)
    moveTo(0f, 0f)
    for (step in 1..steps) {
        val x = wide * step / steps
        val still = ((min(x, wide - x) - calm * 0.4f) / calm).coerceIn(0f, 1f)
        // Every third swing is a big one: a line that's shaken, not a drawing of what's
        // said, which nobody knows before it has been played.
        val turn = x / long * 2 * PI.toFloat()
        lineTo(x, -sin(turn) * swing * (0.72f + 0.28f * cos(turn / 3)) * still)
    }
}

/** How loud the last moments of a recording were: your line swings with it, the newest at the end. */
@Composable
fun Levels(levels: List<Float>, modifier: Modifier = Modifier) {
    val colour = LocalMine.current.line
    Canvas(modifier.height(28.dp)) {
        val apart = 7f
        val wide = size.width / density
        val middle = size.height / density / 2
        val line = Path().apply {
            moveTo(wide, middle)
            var x = wide
            var y = middle
            // Up and down from one to the next.
            for (at in levels.indices) {
                val toX = wide - (at + 1) * apart
                if (toX <= -apart) break
                val toY = middle + (if (at % 2 == 0) -1 else 1) * levels[levels.lastIndex - at] * (middle - 2)
                val half = (x + toX) / 2
                cubicTo(half, y, half, toY, toX, toY)
                x = toX
                y = toY
            }
            lineTo(min(x, 0f), if (x > 0) middle else y)
        }
        alongside { clipRect(0f, 0f, wide, middle * 2) { drawPath(line, colour, style = voiceLine) } }
    }
}

/** A recording goes on. */
@Composable
fun RecordingDot(modifier: Modifier = Modifier) {
    val strong = if (Looks.still) null else rememberInfiniteTransition("recording")
        .animateFloat(1f, 0.35f, infiniteRepeatable(tween(700, easing = LinearEasing), RepeatMode.Reverse), "dot")
    Canvas(modifier.size(10.dp)) { drawCircle(Shade.bad, alpha = strong?.value ?: 1f) }
}
