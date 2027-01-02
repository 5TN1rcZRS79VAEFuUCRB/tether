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
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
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
import kotlin.math.abs
import kotlin.math.roundToInt
import xyz.t3500000.tether.core.swings

private const val THICK = 2.2f
private val voiceLine = Stroke(THICK, cap = StrokeCap.Round, join = StrokeJoin.Round)

/** How far it swings to each side at most, and how long it is from one turn to the next. */
private const val SWING = 10f
private const val PIECE = 5f

/**
 * A voice message: the line, which swings as far as somebody talked loudly.
 * How far it has played, from 0 to 1, a finger can change.
 */
@Composable
fun Wave(
    at: () -> Float,
    hue: Hue,
    /** From its start to its end, if anybody knows. */
    loudness: ByteArray,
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
    val scope = rememberCoroutineScope()
    val along = remember { Along(scope) }
    fun PointerInputScope.part(x: Float) = (x / size.width).coerceIn(0f, 1f).let { if (turned) 1 - it else it }
    Box(
        modifier.height(26.dp)
            .pointerInput(turned) {
                detectTapGestures {
                    along.hold(true)
                    end(part(it.x))
                    along.hold(false)
                }
            }
            .pointerInput(turned) {
                var last = 0f
                fun done() {
                    along.hold(false)
                    end(last)
                }
                detectHorizontalDragGestures({ along.hold(true); last = part(it.x) }, ::done, ::done) { change, _ ->
                    last = part(change.position.x)
                    move(last)
                }
            }
            .drawWithCache {
                val wide = size.width / density - THICK
                val high = size.height / density
                val line = swinging(wide, loudness)
                val colours = Brush.horizontalGradient(hue.both, 0f, wide)
                onDrawBehind {
                    // At its start it's at rest: there it is at once, when another one plays.
                    val gone = wide * now().let { if (it > 0) along.place(it) else 0f.also { along.rest() } }
                    alongside {
                        translate(THICK / 2, high / 2) {
                            clipRect(-THICK, -high, gone, high) { drawPath(line, colours, style = voiceLine) }
                            clipRect(gone, -high, wide + THICK, high) { drawPath(line, colours, 0.42f, voiceLine) }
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
fun Modifier.saysWhere(at: () -> Float, playing: Boolean, words: (Float) -> String, onEnd: (Float) -> Unit): Modifier {
    val now by rememberUpdatedState(at)
    val end by rememberUpdatedState(onEnd)
    var from by remember(playing) { mutableFloatStateOf(Snapshot.withoutReadObservation(at)) }
    val said = if (playing) from else at()
    return saysSlider("Where it's at", if (playing) "Playing from ${words(said)}" else words(said), said, 0f..1f) { to ->
        from = stepped(to, said, now())
        end(from)
    }
}

/** A step further or back is one from where it is now, not from where it was `said` to be. Android's are a twentieth. */
internal fun stepped(to: Float, said: Float, now: Float): Float =
    (if (abs(abs(to - said) - 0.05f) < 0.0001f) now + to - said else to).coerceIn(0f, 1f)

/** From (0, 0) to the right. */
private fun swinging(wide: Float, loudness: ByteArray) = Path().apply {
    val turns = swings(loudness, (wide / PIECE).roundToInt().coerceAtLeast(2).toUInt()).map { -SWING * it }
    val piece = wide / turns.lastIndex
    moveTo(0f, 0f)
    for (at in 1..turns.lastIndex) {
        val half = (at - 0.5f) * piece
        cubicTo(half, turns[at - 1], half, turns[at], at * piece, turns[at])
    }
}

/** How loud the last moments of a recording were, for each picture there is of them. */
@Stable
class Lately {
    private val levels = ArrayDeque<Float>()

    /** When the next one is due, and how far the newest has come in by now, of 1. */
    private var next = 0L
    private var come by mutableFloatStateOf(1f)
    private var count by mutableIntStateOf(0)

    /** For the picture of [now], in nanoseconds. [loudness] is how loud it has been since that was asked last, of 1. */
    fun next(now: Long, loudness: () -> Float) {
        if (now >= next) {
            levels.addFirst(loudness())
            if (levels.size > MOST) levels.removeLast()
            next = (if (now - next < EVERY) next else now) + EVERY
            count++
        }
        come = if (Looks.still) 1f else 1 - (next - now).toFloat() / EVERY
    }

    /** How loud it is to be seen, so many places from the newest: little by little it gets from the one before to its own. */
    internal fun level(at: Int): Float {
        count
        val before = levels.getOrElse(at + 1) { 0f }
        return before + (levels.getOrElse(at) { 0f } - before) * come
    }

    private companion object {
        /** As many as fit on the widest screen. */
        const val MOST = 160
        const val EVERY = 80_000_000L
    }
}

/**
 * How loud the last moments of a recording were: your line swings with it, the newest at the end. Where something is up it
 * stays up, however many come after it: the line swings in its place, and only how far goes along it.
 */
@Composable
fun Levels(lately: Lately, modifier: Modifier = Modifier) {
    val mine = LocalMine.current
    Canvas(modifier.height(28.dp)) {
        val apart = 7f
        val wide = size.width / density
        val middle = size.height / density / 2
        val line = Path().apply {
            moveTo(wide, middle)
            var x = wide
            var y = middle
            var at = 0
            // Up and down from one to the next, until it's out of sight.
            while (x > 0) {
                val toX = wide - (at + 1) * apart
                val toY = middle + (if (at % 2 == 0) -1 else 1) * lately.level(at) * (middle - 2)
                val half = (x + toX) / 2
                cubicTo(half, y, half, toY, toX, toY)
                x = toX
                y = toY
                at++
            }
        }
        val colours = Brush.horizontalGradient(mine.both, 0f, wide)
        alongside { clipRect(0f, 0f, wide, middle * 2) { drawPath(line, colours, style = voiceLine) } }
    }
}

/** A recording goes on. */
@Composable
fun RecordingDot(modifier: Modifier = Modifier) {
    val strong = if (Looks.still) null else rememberInfiniteTransition("recording")
        .animateFloat(1f, 0.35f, infiniteRepeatable(tween(700, easing = LinearEasing), RepeatMode.Reverse), "dot")
    Canvas(modifier.size(10.dp)) { drawCircle(Shade.bad, alpha = strong?.value ?: 1f) }
}
