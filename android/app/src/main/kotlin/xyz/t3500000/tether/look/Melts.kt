package xyz.t3500000.tether.look

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.RememberObserver
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsContext
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.node.requireDensity
import androidx.compose.ui.node.requireGraphicsContext
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.node.requireLayoutDirection
import androidx.compose.ui.platform.LocalGraphicsContext
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** So many milliseconds it takes for one thing to be in another one's place. */
private const val TURNS = 200

/** That's how it does it. */
internal fun <T> turns() = tween<T>(TURNS, easing = LinearOutSlowInEasing)

/** It fades in when it's to be there, and out again, and takes its room with it. On its way out nobody can tap it. */
@Composable
internal fun Fades(there: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    AnimatedVisibility(there, if (there) modifier else modifier then passed, enter = fadeIn(turns()), exit = fadeOut(turns())) { content() }

/** The same for what there is to show. While it goes it's still what it was. */
@Composable
internal fun <T : Any> Fading(what: T?, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
    var kept by remember { mutableStateOf(what) }
    if (what != null) kept = what
    Fades(what != null, modifier) { kept?.let { content(it) } }
}

/** What's under it has that [colour], and turns into another one. */
@Composable
internal fun Modifier.ground(colour: Color): Modifier {
    val now by animateColorAsState(colour, turns(), label = "ground")
    return drawBehind { drawRect(now) }
}

/** There for whoever can use it, and else only partly. */
@Composable
internal fun Modifier.ready(ready: Boolean, otherwise: Float = 0.45f): Modifier {
    val part by animateFloatAsState(if (ready) 1f else otherwise, turns(), label = "ready")
    return graphicsLayer { alpha = part }
}

/**
 * When [with] changes, what there is to see here turns into what it's like from then on. It does so as a whole: nothing in
 * it moves, and what's the same before and after stays as it is all the time. It goes close around what changes: what's on
 * a layer of its own in here, and stays, is at once what it will be.
 */
internal fun Modifier.melts(with: Any?): Modifier = this then Melting(with)

/** With another [by], everything in it is made anew, and fades in over what was there before. */
@Composable
internal fun Anew(by: Any?, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    Box(modifier.melts(by)) { key(by) { content() } }

private data class Melting(val with: Any?) : ModifierNodeElement<Melting.Node>() {
    override fun create() = Node()
    override fun update(node: Node) = node.turn()

    class Node : Modifier.Node(), DrawModifierNode {
        /** What's drawn now, and where that is in what's around it. */
        private var now: GraphicsLayer? = null
        private var at = Offset.Zero

        /** What was there before, and how far it has turned into the other, of 1. */
        private var before: GraphicsLayer? = null
        private var from = Offset.Zero
        private var part = 1f
        private var turning: Job? = null

        /** It's something else from now on. What it was is still on its layer. */
        fun turn() {
            val last = now ?: return
            if (Looks.jumps) return settle()
            val layers = requireGraphicsContext()
            val old = before
            // Still on its way from something else: that's to be seen in it, too.
            before = if (old == null) last else layers.createGraphicsLayer().apply {
                record(requireDensity(), requireLayoutDirection(), last.size) { mix(old, from - at, last, part) }
                layers.releaseGraphicsLayer(old)
                layers.releaseGraphicsLayer(last)
            }
            from = at
            now = null
            part = 0f
            turning?.cancel()
            turning = coroutineScope.launch {
                // What's new can take a while to draw the first time. It only begins then, and is never hurried by it.
                var time = 0f
                eachPicture { passed ->
                    time += min(passed, Glide.LATE) * 1000 / TURNS
                    part = LinearOutSlowInEasing.transform(min(time, 1f))
                    invalidateDraw()
                    time < 1
                }
                settle()
            }
        }

        private fun settle() {
            turning?.cancel()
            before?.let(requireGraphicsContext()::releaseGraphicsLayer)
            before = null
            part = 1f
            invalidateDraw()
        }

        override fun ContentDrawScope.draw() {
            val layer = now ?: requireGraphicsContext().createGraphicsLayer().also { now = it }
            layer.record { this@draw.drawContent() }
            at = requireLayoutCoordinates().positionInParent()
            val old = before
            if (old == null) drawLayer(layer) else mix(old, from - at, layer, part)
        }

        private fun forget() {
            turning?.cancel()
            val layers = requireGraphicsContext()
            listOfNotNull(now, before).forEach(layers::releaseGraphicsLayer)
            now = null
            before = null
            part = 1f
        }

        override fun onReset() = forget()
        override fun onDetach() = forget()
    }
}

/** One on its way to be the other. Each is there in its part and they add up, so what's in both is there all the time. */
private fun DrawScope.mix(old: GraphicsLayer, beside: Offset, new: GraphicsLayer, part: Float) {
    val (was, now) = Rect(beside, old.size.toSize()) to Rect(Offset.Zero, new.size.toSize())
    // Letters and shadows can lean out of it.
    val room = Rect(minOf(was.left, now.left), minOf(was.top, now.top), maxOf(was.right, now.right), maxOf(was.bottom, now.bottom))
        .inflate(12.dp.toPx())
    val canvas = drawContext.canvas
    canvas.saveLayer(room, Paint())
    canvas.saveLayer(room, Paint().apply { alpha = 1 - part })
    translate(beside.x, beside.y) { drawLayer(old) }
    canvas.restore()
    canvas.saveLayer(room, Paint().apply { alpha = part; blendMode = BlendMode.Plus })
    drawLayer(new)
    canvas.restore()
    canvas.restore()
}

/**
 * Things one under the other, [apart] from each other, and in the [middle] of the page if so. What comes among them fades in,
 * what goes fades out, and the others make room little by little. One that gets higher or lower by itself takes those under
 * it along. So does all of it with what's under [itself], unless that looks after it.
 */
@Composable
internal fun Eases(
    modifier: Modifier = Modifier, apart: Dp = 0.dp, middle: Boolean = false, itself: Boolean = true, content: @Composable () -> Unit,
) {
    val layers = LocalGraphicsContext.current
    val scope = rememberCoroutineScope()
    val shelf = remember(layers, apart, middle, itself) { Shelf(apart, middle, itself, layers, scope) }
    Layout(content, modifier.then(shelf.drawing), shelf)
}

private class Shelf(
    private val apart: Dp, private val middle: Boolean, private val itself: Boolean, private val layers: GraphicsContext,
    private val scope: CoroutineScope,
) : MeasurePolicy, RememberObserver {
    /** One of the things, on a layer of its own: there's still its picture when the thing itself is gone. */
    private class Thing(val layer: GraphicsLayer, var top: Int, var seen: Float) {
        val way = Glide(0f)

        /** So many seconds later. Is there more to come? */
        fun step(passed: Float, goes: Boolean): Boolean {
            val nears = way.nears(QUICK, passed)
            seen = (seen + (if (goes) -1 else 1) * passed * 1000 / TURNS).coerceIn(0f, 1f)
            show()
            return if (goes) seen > 0 else nears || seen < 1
        }

        fun show() {
            layer.translationY = way.away
            layer.alpha = seen
        }
    }

    private val there = LinkedHashMap<Measurable, Thing>()
    private val leaving = mutableListOf<Thing>()
    private val height = Height()
    private var wide = -1
    private var going: Job? = null

    /** There's another picture of it to be made. */
    private var pictures by mutableIntStateOf(0)

    /** What has gone is under the rest for a moment. */
    val drawing = Modifier.drawWithContent {
        pictures
        fun ContentDrawScope.all() {
            leaving.forEach { drawLayer(it.layer) }
            drawContent()
        }
        if (height.moves) cutUnder(height.high) { this@drawWithContent.all() } else all()
    }

    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        pictures
        val all = measurables.map { it.measure(constraints.copy(minWidth = 0, minHeight = 0)) }
        val gap = apart.roundToPx()
        val whole = max(all.sumOf { it.height + gap } - gap, 0)
        val same = there.size == measurables.size && there.keys.withIndex().all { (at, one) -> one === measurables[at] }
        // The first time it's all there, and when it's turned to its side.
        val atOnce = Looks.jumps || wide != constraints.maxWidth
        wide = constraints.maxWidth
        var top = 0
        val before = LinkedHashMap(there)
        there.clear()
        all.forEachIndexed { at, one ->
            val thing = before.remove(measurables[at])?.also { if (!same && !atOnce) it.way.away += it.top - top }
                ?: Thing(layers.createGraphicsLayer(), top, if (atOnce) 1f else 0f)
            thing.top = top
            thing.show()
            there[measurables[at]] = thing
            top += one.height + gap
        }
        if (atOnce) before.values.forEach { layers.releaseGraphicsLayer(it.layer) } else leaving += before.values
        if (atOnce || !itself) height.at(whole) else height.wants(whole, follows = same)
        if (height.moves || !same && !atOnce) go()
        val across = max(all.maxOfOrNull { it.width } ?: 0, constraints.minWidth)
        return layout(across, height.shown) {
            all.forEachIndexed { at, one ->
                val thing = there.getValue(measurables[at])
                one.placeRelativeWithLayer(if (middle) (across - one.width) / 2 else 0, thing.top, layer = thing.layer)
            }
        }
    }

    private fun go() {
        if (going?.isActive == true) return
        going = scope.launch {
            eachPicture { passed ->
                // All of them, whatever the ones before say.
                var more = height.nears(QUICK, passed)
                for (thing in there.values) more = thing.step(passed, goes = false) || more
                val gone = leaving.filterNot { it.step(passed, goes = true) }
                leaving -= gone
                gone.forEach { layers.releaseGraphicsLayer(it.layer) }
                more = more || leaving.isNotEmpty()
                pictures++
                more
            }
        }
    }

    // Only to know how large it would be.
    private fun IntrinsicMeasureScope.high(all: List<Int>) = max(all.sumOf { it + apart.roundToPx() } - apart.roundToPx(), 0)
    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        high(measurables.map { it.minIntrinsicHeight(width) })
    override fun IntrinsicMeasureScope.maxIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        high(measurables.map { it.maxIntrinsicHeight(width) })
    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        measurables.maxOfOrNull { it.minIntrinsicWidth(height) } ?: 0
    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        measurables.maxOfOrNull { it.maxIntrinsicWidth(height) } ?: 0

    override fun onRemembered() = Unit
    override fun onAbandoned() = onForgotten()
    override fun onForgotten() {
        (there.values + leaving).forEach { layers.releaseGraphicsLayer(it.layer) }
        there.clear()
        leaving.clear()
    }
}
